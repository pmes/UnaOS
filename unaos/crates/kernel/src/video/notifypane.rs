//! CHARTER: Principia — fulfiller (a Settings pane: the program reports its rules, a press is handed back to it)
//!
//! NOTIFYPANE (rmbp-ledger B435, MACPARITY rows 24/26; SHELLPLAT "Elessar", LEDGER SR10297): Settings > Notifications' two hands.
//! The rules (Do Not Disturb, its hours, each app's Allow / Style / Sound) are the desktop program's (`notice_core::rules`): it
//! reports the table ([`report`]) and Settings draws it. A press ([`choose`]) is drawn at once, handed to the program, which
//! uses it from then on, and stored like every other setting; a store write that fails is said to the person, once until one
//! succeeds. With no program there is no table and the pane says so. Goes to ring 3 with Settings.
//!
//! Wire: `[notifypane] rules apps=<n> dnd=<0|1> dnd_window=<f>-<u>` at each report, `[notifypane] set <key>=<v> taken=<0|1>
//! saved=<0|1>` for each choice.
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use notice_core::rules::{self, Rules};
pub use notice_core::rules::{KEY_DND, KEY_DND_FROM, KEY_DND_UNTIL};
use prefs_core::notify::{self as pn, Rule};
use prefs_core::PrefValue;

/// The program's last report; `None` = no program.
static TABLE: crate::sync::Mutex<Option<Rules>> = crate::sync::Mutex::new(None);
/// Do Not Disturb's switch in it (a painter's one load).
static DND: AtomicBool = AtomicBool::new(false);
/// Choices the program has not been told and the store has not been given; the later one for a key wins.
static OWED: crate::sync::Mutex<Vec<(String, PrefValue)>> = crate::sync::Mutex::new(Vec::new());
/// The table changed since Settings last painted it.
static STALE: AtomicBool = AtomicBool::new(false);
/// Failed store writes said to the person this boot, and whether the last one failed.
static SAID: AtomicU32 = AtomicU32::new(0);
static FAILING: AtomicBool = AtomicBool::new(false);
/// `tests elessar`: the next store write is not made, as on a full disk.
#[cfg(feature = "witness")]
pub static FAIL_NEXT: AtomicBool = AtomicBool::new(false);

fn set(t: Option<Rules>) {
    DND.store(t.as_ref().is_some_and(|t| t.dnd), Ordering::Relaxed);
    *TABLE.lock() = t;
    STALE.store(true, Ordering::Relaxed);
}

/// `OP_RULES`: the rules in force now. `false` = not a table.
pub fn report(b: &[u8]) -> bool {
    let Some(t) = Rules::parse(b) else { return false };
    serial_println!("[notifypane] rules apps={} dnd={} dnd_window={}-{}", t.apps.len(), t.dnd as u8, t.from, t.until);
    set(Some(t));
    true
}
/// The program ended.
pub fn gone() {
    set(None);
}

/// The session changed: a choice not handed on yet is not the next person's.
pub fn session_end() {
    gone();
    OWED.lock().clear();
    FAILING.store(false, Ordering::Release);
}

/// What Settings draws; `None` = the desktop program is not running.
pub fn table() -> Option<Rules> {
    TABLE.lock().clone()
}
pub fn dnd() -> bool {
    DND.load(Ordering::Relaxed)
}
/// Settings asks: did the table change since its last paint?
pub fn take_stale() -> bool {
    STALE.swap(false, Ordering::Relaxed)
}

/// Settings' press: drawn now; told and stored by [`service`] (never a bus call in the click router).
pub fn choose(key: &str, v: PrefValue) {
    if let Some(t) = TABLE.lock().as_mut() {
        t.choose(key, v.clone());
        DND.store(t.dnd, Ordering::Relaxed);
    }
    let mut o = OWED.lock();
    o.retain(|c| c.0 != key);
    o.push((key.into(), v));
}
/// Flip Do Not Disturb.
pub fn toggle_dnd() {
    choose(KEY_DND, PrefValue::Bool(!dnd()));
}
/// Flip field `f` (`pn::FIELDS`) of row `i`.
pub fn toggle(i: usize, f: usize) {
    let Some((app, r)) = table().and_then(|t| t.apps.get(i).cloned()) else { return };
    let r = Rule { allow: r.allow ^ (f == 0), center: r.center ^ (f == 1), sound: r.sound ^ (f == 2) };
    choose(&pn::key_of(&app, f), pn::value(&r, f));
}
/// Move the hours' start (`which` = 0) or end one hour, wrapping.
pub fn step_window(which: usize, d: i64) {
    let Some(t) = table() else { return };
    let (key, h) = if which == 0 { (KEY_DND_FROM, t.from) } else { (KEY_DND_UNTIL, t.until) };
    choose(key, PrefValue::Int((h as i64 + d).rem_euclid(24)));
}

/// With no program to ask, the alert sound follows what is stored.
pub fn stored_sound() -> bool {
    let mut r = Rules::default();
    for key in [KEY_DND, KEY_DND_FROM, KEY_DND_UNTIL, &pn::key_of("system", 2)] {
        if let Some(v) = crate::prefs_client::sys_get(key) {
            r.choose(key, v);
        }
    }
    !r.quiet(super::notify::local_min()) && r.of(b"system").sound
}

/// Failed store writes said so far (a fixture).
pub fn said() -> u32 {
    SAID.load(Ordering::Relaxed)
}

/// The desktop pass: hand each choice to the program, then store it.
pub fn service() {
    let owed = match OWED.try_lock() {
        Some(mut o) if !o.is_empty() => core::mem::take(&mut *o),
        _ => return,
    };
    for (key, v) in owed {
        let taken = super::deskprog::event(notice_core::wire::EV_CHOICE, &rules::choice(&key, &v));
        #[cfg(feature = "witness")]
        let skip = FAIL_NEXT.swap(false, Ordering::AcqRel);
        #[cfg(not(feature = "witness"))]
        let skip = false;
        let word = v.to_literal();
        let saved = !skip && crate::prefs_client::pref_set(crate::prefs::NS, &key, v).is_ok();
        serial_println!("[notifypane] set {}={} taken={} saved={}", key, word, taken as u8, saved as u8);
        if !saved && !FAILING.swap(true, Ordering::AcqRel) {
            SAID.fetch_add(1, Ordering::Relaxed);
            super::deskprog::alert(
                "Choice not saved",
                if taken { "It is in use now, but it could not be written to the disk and will be gone after you log out." } else { "It could not be written to the disk and is not in use." },
            );
        } else if saved {
            FAILING.store(false, Ordering::Release);
        }
    }
}
