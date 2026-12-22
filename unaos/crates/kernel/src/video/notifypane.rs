//! CHARTER: Kernel — settings
//!
//! NOTIFYPANE (rmbp-ledger B435, MACPARITY rows 24/26): Settings > Notifications' half of the rules — Do Not Disturb, its hours
//! and each app's `system.notify.<app>.{allow,style,sound}`, as the kernel's CACHED CELL of Principia's keys (R79; the rules
//! themselves are `prefs_core::notify`, both rings). It holds every stored stanza, loaded ONCE at login, and every app that
//! posted ([`seen`]). Settings changes a rule LIVE here and latches ONE store write per changed field, drained by [`service`]
//! (never a bus call in the click router). What a post then becomes is the desktop program's to decide: it reads the same
//! keys at each post (SHELLPLAT "Elessar" S6). Goes to ring 3 with Settings.
//!
//! Wire: `[notifypane] loaded apps=<n> dnd=<0|1> dnd_window=<f>-<u> via=login`, `[notify] dnd=<0|1> via=settings`,
//! `[notifypane] set app=<a> <field>=<v> applied=1`, `[notifypane] saved <key> ok=<0|1>`, `[notifypane] window <f>-<u>
//! applied=1`, and `tests notifypane` → `:: NOTIFYPANE: apps=<n> allow=<n> dnd_window=<f>-<u> -> PASS ::`.

use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use prefs_core::notify::{self as pn, Rule};
use prefs_core::PrefValue;

/// Apps the cell holds (the pane lists them; a post from an app beyond this reads the default rule).
pub const APPS: usize = 24;
/// Principia's schedule keys (namespace `system`).
pub const KEY_DND: &str = "notify.dnd";
pub const KEY_DND_FROM: &str = "notify.dnd_from";
pub const KEY_DND_UNTIL: &str = "notify.dnd_until";

#[derive(Clone, Copy)]
struct Ent {
    name: [u8; pn::APP_MAX],
    nl: u8,
    rule: Rule,
    /// Store writes owed: bit f = `pn::FIELDS[f]`.
    owed: u8,
}

impl Ent {
    const EMPTY: Ent = Ent { name: [0; pn::APP_MAX], nl: 0, rule: pn::DEFAULT, owed: 0 };
    fn name(&self) -> &str {
        core::str::from_utf8(&self.name[..self.nl as usize]).unwrap_or("?")
    }
}

struct Cell {
    e: [Ent; APPS],
    n: usize,
}

static CELL: crate::sync::Mutex<Cell> = crate::sync::Mutex::new(Cell { e: [Ent::EMPTY; APPS], n: 0 });
static LOADED: AtomicBool = AtomicBool::new(false);
static FROM: AtomicU32 = AtomicU32::new(0);
static UNTIL: AtomicU32 = AtomicU32::new(0);
static WIN_OWED: AtomicBool = AtomicBool::new(false);
/// The pane's rows changed (a new app was seen, the store loaded): Settings repaints on its pass.
static STALE: AtomicBool = AtomicBool::new(false);
/// Do Not Disturb's switch, and a store write owed for it.
static DND: AtomicBool = AtomicBool::new(false);
static DND_OWED: AtomicBool = AtomicBool::new(false);

/// A name the cell can key (one Principia key segment, not `dnd*`).
fn keyable(app: &[u8]) -> Option<&str> {
    let s = core::str::from_utf8(app).ok()?;
    (!s.is_empty() && s.len() <= pn::APP_MAX && prefs_core::valid_segment(s) && !pn::RESERVED.contains(&s)).then_some(s)
}

fn find(c: &Cell, app: &str) -> Option<usize> {
    c.e[..c.n].iter().position(|e| e.name() == app)
}

fn insert(c: &mut Cell, app: &str) -> Option<usize> {
    if let Some(i) = find(c, app) {
        return Some(i);
    }
    if c.n >= APPS {
        return None;
    }
    let i = c.n;
    c.e[i] = Ent::EMPTY;
    c.e[i].name[..app.len()].copy_from_slice(app.as_bytes());
    c.e[i].nl = app.len() as u8;
    c.n += 1;
    STALE.store(true, Ordering::Relaxed);
    Some(i)
}

/// An app posted: Settings lists it from now on.
pub fn seen(app: &[u8]) {
    if let (Some(a), Some(mut c)) = (keyable(app), CELL.try_lock()) {
        insert(&mut c, a);
    }
}

/// Do Not Disturb's switch.
pub fn dnd() -> bool {
    DND.load(Ordering::Relaxed)
}
/// Settings' switch: LIVE, one store write latched.
pub fn set_dnd(on: bool) {
    DND.store(on, Ordering::Relaxed);
    DND_OWED.store(true, Ordering::Release);
    serial_println!("[notify] dnd={} via=settings", on as u8);
}

/// The schedule `(from, until)` in local hours (equal = none).
pub fn window() -> (u32, u32) {
    (FROM.load(Ordering::Relaxed), UNTIL.load(Ordering::Relaxed))
}

/// The schedule is on and the local hour is inside it.
pub fn in_window_now() -> bool {
    let (f, u) = window();
    f != u && super::appearance::local_hour().is_some_and(|h| pn::in_window(h, f, u))
}

/// The pane's rows: `(app, rule)` in first-seen order.
pub fn rows() -> Vec<(String, Rule)> {
    let c = CELL.lock();
    c.e[..c.n].iter().map(|e| (String::from(e.name()), e.rule)).collect()
}

/// Settings' change: flip field `f` (`pn::FIELDS`) of row `i` LIVE, latch its store write.
pub fn toggle(i: usize, f: usize) {
    let mut c = CELL.lock();
    if i >= c.n || f >= pn::FIELDS.len() {
        return;
    }
    let e = &mut c.e[i];
    match f {
        0 => e.rule.allow = !e.rule.allow,
        1 => e.rule.center = !e.rule.center,
        _ => e.rule.sound = !e.rule.sound,
    }
    e.owed |= 1 << f;
    serial_println!("[notifypane] set app={} {}={} applied=1", e.name(), pn::FIELDS[f], pn::value(&e.rule, f).to_literal());
}

/// Settings' schedule step: `which` 0 = from, 1 = until; `d` = ±1 hour (wrapping). LIVE, one store write latched.
pub fn step_window(which: usize, d: i32) {
    let a = if which == 0 { &FROM } else { &UNTIL };
    let v = (a.load(Ordering::Relaxed) as i32 + d).rem_euclid(24) as u32;
    a.store(v, Ordering::Relaxed);
    WIN_OWED.store(true, Ordering::Release);
    let (f, u) = window();
    serial_println!("[notifypane] window {}-{} applied=1 on={}", f, u, (f != u) as u8);
}

/// Settings asks: did the rows change since its last paint?
pub fn take_stale() -> bool {
    STALE.swap(false, Ordering::Relaxed)
}

fn load_service() {
    if LOADED.load(Ordering::Relaxed) {
        return;
    }
    #[cfg(feature = "login")]
    {
        let mut nm = [0u8; crate::fs::users::NAME_MAX];
        if crate::fs::users::whoami(&mut nm).is_none() {
            return;
        }
        LOADED.store(true, Ordering::Relaxed);
        let f = crate::prefs_client::sys_int(KEY_DND_FROM, 0, 23).unwrap_or(0) as u32;
        let u = crate::prefs_client::sys_int(KEY_DND_UNTIL, 0, 23).unwrap_or(0) as u32;
        FROM.store(f, Ordering::Relaxed);
        UNTIL.store(u, Ordering::Relaxed);
        DND.store(crate::prefs_client::sys_flag(KEY_DND).unwrap_or(false), Ordering::Relaxed);
        let list = crate::prefs_client::pref_list(Some(crate::prefs::NS)).unwrap_or_default();
        let mut c = CELL.lock();
        for (_, k, v) in list.iter() {
            let Some((app, fi)) = pn::parse_key(k) else { continue };
            if let Some(i) = insert(&mut c, app) {
                pn::apply(&mut c.e[i].rule, fi, v);
            }
        }
        let n = c.n;
        drop(c);
        serial_println!("[notifypane] loaded apps={} dnd={} dnd_window={}-{} via=login", n, dnd() as u8, f, u);
    }
}

/// The desktop pass: the login load, then the latched store writes (bus calls here, never in a router).
pub fn service() {
    static REG: AtomicBool = AtomicBool::new(false);
    if !REG.swap(true, Ordering::Relaxed) {
        crate::tests::register("notifypane", test);
    }
    load_service();
    if DND_OWED.swap(false, Ordering::AcqRel) {
        let r = crate::prefs_client::pref_set(crate::prefs::NS, KEY_DND, PrefValue::Bool(dnd()));
        serial_println!("[notifypane] saved {} ok={}", KEY_DND, r.is_ok() as u8);
    }
    if WIN_OWED.swap(false, Ordering::AcqRel) {
        let (f, u) = window();
        let a = crate::prefs_client::pref_set(crate::prefs::NS, KEY_DND_FROM, PrefValue::Int(f as i64));
        let b = crate::prefs_client::pref_set(crate::prefs::NS, KEY_DND_UNTIL, PrefValue::Int(u as i64));
        serial_println!("[notifypane] saved notify.dnd_window {}-{} ok={}", f, u, (a.is_ok() && b.is_ok()) as u8);
    }
    let owed: Vec<(String, usize, PrefValue)> = {
        let Some(mut c) = CELL.try_lock() else { return };
        let n = c.n;
        let mut v = Vec::new();
        for e in c.e[..n].iter_mut() {
            for f in 0..pn::FIELDS.len() {
                if e.owed & (1 << f) != 0 {
                    v.push((pn::key_of(e.name(), f), f, pn::value(&e.rule, f)));
                }
            }
            e.owed = 0;
        }
        v
    };
    for (k, _, v) in owed {
        let r = crate::prefs_client::pref_set(crate::prefs::NS, &k, v);
        serial_println!("[notifypane] saved {} ok={}", k, r.is_ok() as u8);
    }
}

/// `tests notifypane`: a new poster joins the list once with the default rule, a change is live, the schedule wraps midnight.
/// Nothing is saved. (The rules' effect on a post is `notice_core`'s, host-tested, and `tests elessar`'s.)
pub fn test() {
    const APP: &[u8] = b"npfixture";
    let mine = || rows().iter().filter(|(a, _)| a.as_bytes() == APP).map(|(_, r)| *r).collect::<Vec<Rule>>();
    seen(APP);
    seen(APP);
    let listed = mine() == [pn::DEFAULT];
    let k = rows().iter().position(|(a, _)| a.as_bytes() == APP);
    if let Some(k) = k {
        toggle(k, 0);
    }
    let live = mine() == [Rule { allow: false, ..pn::DEFAULT }];
    {
        let mut c = CELL.lock();
        if let Some(i) = find(&c, "npfixture") {
            let n = c.n;
            c.e.copy_within(i + 1..n, i);
            c.n -= 1;
        }
    }
    STALE.store(true, Ordering::Relaxed);
    let wraps = pn::in_window(23, 22, 7) && pn::in_window(6, 22, 7) && !pn::in_window(7, 22, 7) && !pn::in_window(12, 12, 12);
    let rs = rows();
    let (f, u) = window();
    serial_println!(
        ":: NOTIFYPANE: apps={} allow={} dnd_window={}-{} -> {} :: listed={} live={} window={}",
        rs.len(), rs.iter().filter(|(_, r)| r.allow).count(), f, u, if listed && live && wraps { "PASS" } else { "FAIL" }, listed as u8, live as u8, wraps as u8
    );
}
