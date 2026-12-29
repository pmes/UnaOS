//! Who may show what: each poster's rule, Do Not Disturb and its hours, as the desktop program holds them for a session.
//! [`Rules::load`] is the store's word; what the person chose in Settings since then lies over it ([`Rules::choose`]), so a
//! choice counts from the press on, whether or not the store took it. [`Rules::to_bytes`] is the table Settings draws.

use alloc::string::String;
use alloc::vec::Vec;
use prefs_core::notify::{self as pn, Rule};
use prefs_core::PrefValue;

pub const KEY_DND: &str = "notify.dnd";
pub const KEY_DND_FROM: &str = "notify.dnd_from";
pub const KEY_DND_UNTIL: &str = "notify.dnd_until";

/// Posters the table holds (a post from one beyond this meets the default rule).
pub const APPS: usize = 24;
/// Bytes [`Rules::to_bytes`] can take.
pub const TABLE_MAX: usize = 4 + APPS * (2 + pn::APP_MAX);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rules {
    /// In the order they were first seen: a row Settings drew stays where it is.
    pub apps: Vec<(String, Rule)>,
    pub dnd: bool,
    /// Do Not Disturb's hours, local; equal = none.
    pub from: u32,
    pub until: u32,
    chosen: Vec<(String, PrefValue)>,
}

/// `<key>` NUL `<literal>`: one choice as it crosses ([`crate::wire::EV_CHOICE`]).
pub fn choice(key: &str, v: &PrefValue) -> Vec<u8> {
    let mut b = Vec::from(key.as_bytes());
    b.push(0);
    b.extend_from_slice(v.to_literal().as_bytes());
    b
}
pub fn choice_parse(b: &[u8]) -> Option<(&str, PrefValue)> {
    let (k, v) = core::str::from_utf8(b).ok()?.split_once('\0')?;
    ours(k).then_some((k, PrefValue::from_literal(v).ok()?))
}
/// Is `key` (of namespace `system`) one of the notification rules?
pub fn ours(key: &str) -> bool {
    matches!(key, KEY_DND | KEY_DND_FROM | KEY_DND_UNTIL) || pn::parse_key(key).is_some()
}

impl Rules {
    /// The stored values (`<key> = <literal>` lines of namespace `system`, other keys ignored) with this session's choices over
    /// them. The posters already listed stay.
    pub fn load(&mut self, list: &str) {
        (self.dnd, self.from, self.until) = (false, 0, 0);
        self.apps.iter_mut().for_each(|a| a.1 = pn::DEFAULT);
        for l in list.lines() {
            let Some((k, v)) = l.split_once(" = ") else { continue };
            if let Ok(v) = PrefValue::from_literal(v) {
                self.put(k.strip_prefix("system.").unwrap_or(k), &v);
            }
        }
        for (k, v) in core::mem::take(&mut self.chosen) {
            self.choose(&k, v);
        }
    }

    fn put(&mut self, key: &str, v: &PrefValue) {
        let hour = |v: &PrefValue| v.as_int().map_or(0, |h| h.clamp(0, 23) as u32);
        match key {
            KEY_DND => self.dnd = v.as_bool().unwrap_or(false),
            KEY_DND_FROM => self.from = hour(v),
            KEY_DND_UNTIL => self.until = hour(v),
            _ => {
                if let Some((app, f)) = pn::parse_key(key) {
                    if let Some(i) = self.row(app) {
                        pn::apply(&mut self.apps[i].1, f, v);
                    }
                }
            }
        }
    }

    /// The person's choice: it counts from now on, for this session.
    pub fn choose(&mut self, key: &str, v: PrefValue) {
        self.put(key, &v);
        self.chosen.retain(|c| c.0 != key);
        self.chosen.push((key.into(), v));
    }

    fn row(&mut self, app: &str) -> Option<usize> {
        let at = self.apps.iter().position(|a| a.0 == app);
        if at.is_none() && self.apps.len() < APPS {
            self.apps.push((app.into(), pn::DEFAULT));
            return Some(self.apps.len() - 1);
        }
        at
    }

    /// `app` posted: Settings lists it from now on.
    pub fn seen(&mut self, app: &[u8]) {
        if let Some(a) = core::str::from_utf8(app).ok().filter(|a| a.len() <= pn::APP_MAX && prefs_core::valid_segment(a) && !pn::RESERVED.contains(a)) {
            let _ = self.row(a);
        }
    }

    pub fn of(&self, app: &[u8]) -> Rule {
        self.apps.iter().find(|a| a.0.as_bytes() == app).map_or(pn::DEFAULT, |a| a.1)
    }

    /// Inside the hours at local minute `min` (`u32::MAX`: no clock is set)?
    pub fn scheduled(&self, min: u32) -> bool {
        min != u32::MAX && pn::in_window(min / 60, self.from, self.until)
    }
    pub fn quiet(&self, min: u32) -> bool {
        self.dnd || self.scheduled(min)
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = alloc::vec![self.dnd as u8, self.from as u8, self.until as u8, self.apps.len().min(APPS) as u8];
        for (name, r) in self.apps.iter().take(APPS) {
            b.push(r.allow as u8 | (r.center as u8) << 1 | (r.sound as u8) << 2);
            b.push(name.len() as u8);
            b.extend_from_slice(name.as_bytes());
        }
        b
    }
    pub fn parse(b: &[u8]) -> Option<Rules> {
        let mut r = Rules { dnd: *b.first()? != 0, from: *b.get(1)? as u32 % 24, until: *b.get(2)? as u32 % 24, ..Rules::default() };
        let (n, mut at) = (*b.get(3)? as usize, 4);
        for _ in 0..n.min(APPS) {
            let (bits, nl) = (*b.get(at)?, *b.get(at + 1)? as usize);
            let name = core::str::from_utf8(b.get(at + 2..at + 2 + nl)?).ok()?;
            if nl > pn::APP_MAX || !prefs_core::valid_segment(name) {
                return None;
            }
            r.apps.push((name.into(), Rule { allow: bits & 1 != 0, center: bits & 2 != 0, sound: bits & 4 != 0 }));
            at += 2 + nl;
        }
        Some(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STORE: &str = "system.audio.mute = false\nsystem.notify.dnd_from = 22\nsystem.notify.dnd_until = 7\nsystem.notify.quarry.allow = false\nsystem.notify.quarry.style = \"center\"\n";

    #[test]
    fn the_store_then_the_choices() {
        let mut r = Rules::default();
        r.load(STORE);
        assert_eq!(r.of(b"quarry"), Rule { allow: false, center: true, sound: true });
        assert_eq!(r.of(b"other"), pn::DEFAULT);
        assert!(r.quiet(23 * 60) && r.quiet(6 * 60) && !r.quiet(7 * 60) && !r.quiet(u32::MAX));
        // a choice the store never took still holds after the next load, and the later of two wins
        r.choose("notify.quarry.allow", PrefValue::Bool(true));
        r.choose(KEY_DND, PrefValue::Bool(false));
        r.choose(KEY_DND, PrefValue::Bool(true));
        r.load(STORE);
        assert!(r.of(b"quarry").allow && r.quiet(u32::MAX));
        assert_eq!(r.chosen.len(), 2);
    }

    #[test]
    fn posters_keep_their_rows_and_the_table_crosses() {
        let mut r = Rules::default();
        r.seen(b"zeta");
        r.seen(b"zeta");
        r.seen(b"dnd");
        r.seen(b"no such name");
        r.load(STORE);
        assert_eq!(r.apps.iter().map(|a| a.0.as_str()).collect::<Vec<_>>(), ["zeta", "quarry"]);
        let b = r.to_bytes();
        assert_eq!(Rules::parse(&b), Some(r.clone()));
        (0..b.len()).for_each(|n| assert_eq!(Rules::parse(&b[..n]), None));
        (0..40).for_each(|k| r.seen(alloc::format!("application{:05}", k).as_bytes()));
        assert_eq!((r.apps.len(), r.to_bytes().len() <= TABLE_MAX), (APPS, true));
    }

    #[test]
    fn a_choice_names_a_rule_and_nothing_else() {
        let b = choice("notify.quarry.style", &PrefValue::Str("center".into()));
        assert_eq!(choice_parse(&b), Some(("notify.quarry.style", PrefValue::Str("center".into()))));
        assert_eq!(choice_parse(b"audio.mute\0true"), None);
        assert_eq!(choice_parse(b"notify.dnd"), None);
    }
}
