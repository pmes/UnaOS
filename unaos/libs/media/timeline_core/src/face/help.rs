// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The editor face's keys HELP overlay (FACECORE 4c-i, STRIAFACEHELP, LEDGER SR1316): its state ([`HelpState`]: shown, the
//! search query) and its roads, transcribed from stria nle_face.rs (`help_input`, `help_type_input`, `help_search_verb`,
//! `help_rows_shown`, the `help` word, `help_field`, `help_query_text` at 0274a9afb): the pointer while it shows, typing /
//! BackSpace / Enter / a chord, the `help <q>` search and its no-match rule, the toggle, the dismiss, which rows show.
//!
//! CHARTER: Stria — shared-core. A child of [`super`] (the face core both Stria faces run). The rows are the face's ONE
//! cached [`HelpTable`] (STRIAKEYSDEFAULT SR1312); a key's dismiss stays [`super::route`]'s `help_shown` arm. PAINT is the
//! face's (the host's `paint_help` over [`HelpState::rows`] and [`HelpState::query_line`]; the kernel's `help_over`).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::{Event, HelpTable, Input, KeyIn, State};
use crate::keys;

/// The help overlay's state (NLE5DKEYSHELP SR744: shown; STRIAHELPSEARCH SR874: the query its rows are filtered by). A
/// value BESIDE [`State`] (which is `Copy`): the host face holds it as `Face::help`; the on-UnaOS face (the kernel Player's
/// EDL band) holds a `static HELP_SHOWN` today and adopts this value per open EDL (the bench), STRIA.ELF later.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HelpState {
    pub shown: bool,
    pub query: Option<String>,
}

impl HelpState {
    /// The word `help`: shown flips and the query goes (the host's verb arm).
    pub fn toggle(&mut self) {
        self.shown = !self.shown;
        self.query = None;
    }
    /// [`super::Route::Dismiss`] performed: the help hides (the query stays, as the host's key dismiss left it).
    pub fn hide(&mut self) {
        self.shown = false;
    }
    /// The rows the help shows: the table's, filtered by the query ([`help_filter`]); with no query exactly `t.rows()`.
    pub fn rows(&self, t: &HelpTable) -> Vec<(String, &'static str)> {
        match &self.query {
            Some(q) => help_filter(t.rows(), q),
            None => t.rows().to_vec(),
        }
    }
    /// STRIAHELPMORE (SR977): the query line the help draws on the band's first line (`find: <q>_`); `None` without one.
    pub fn query_line(&self) -> Option<String> {
        self.query.as_deref().map(|q| format!("find: {q}_"))
    }
}

/// STRIAHELPSEARCH (SR874) / STRIAHELPSEARCHLIVE (SR941): the rows whose keys, phrase or the phrase's action word contain
/// `q` (ASCII case-insensitive).
pub fn help_filter(rows: &[(String, &'static str)], q: &str) -> Vec<(String, &'static str)> {
    let q = q.to_ascii_lowercase();
    rows.iter().filter(|(k, p)| k.to_ascii_lowercase().contains(&q) || p.to_ascii_lowercase().contains(&q) || help_action(p).to_ascii_lowercase().contains(&q)).cloned().collect()
}

/// The KEYS action a help row's phrase names: the [`keys::HELP`] entry with that phrase, else the phrase itself.
fn help_action(p: &str) -> &str {
    keys::HELP.iter().find(|(_, ph)| *ph == p).map_or(p, |&(a, _)| a)
}

/// The refusal of a query no row matches (the search word's and the typed character's one text).
pub fn no_match_note(q: &str) -> String {
    format!("help: no key matches \"{q}\"")
}

/// STRIAHELPMORE (SR977): the word the bar's query field's Enter runs: `help` for a blank text, else `help <q>`.
pub fn help_field_word(q: &str) -> String {
    let q = q.trim();
    if q.is_empty() { "help".to_string() } else { format!("help {q}") }
}

/// What the `help <q>` word did ([`help_search`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Searched {
    /// A blank query: the face runs the bare word `help` (the toggle).
    Toggle,
    /// No row matches: the face shows this note; the state is untouched.
    Refused(String),
    /// Shown, filtered by the query.
    Shown,
}

/// The `help <words>` form: `None` for any other word (bare `help` included).
pub fn help_search(hs: &mut HelpState, t: &HelpTable, v: &str) -> Option<Searched> {
    let mut words = v.split_whitespace();
    if words.next() != Some("help") || v == "help" {
        return None;
    }
    let q = words.collect::<Vec<_>>().join(" ");
    if q.is_empty() {
        return Some(Searched::Toggle);
    }
    if help_filter(t.rows(), &q).is_empty() {
        return Some(Searched::Refused(no_match_note(&q)));
    }
    hs.shown = true;
    hs.query = Some(q);
    Some(Searched::Shown)
}

/// What the help took ([`help_input`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelpAct {
    /// Taken (`true`: repaint).
    Taken(bool),
    /// A typed character that would leave no row: the face shows this note (repaint); the query is kept.
    Refused(String),
}

/// A key as the host spells it: `(spelling, came as text)`. A host key is itself; a ring byte is named through
/// [`keys::ring_key`]: a printable byte is its character as text, a named key its GTK name ([`keys::NAMED`]), a Ctrl chord
/// `Ctrl+<c>` / `Ctrl+Return`; 0x09, which the kernel's fold sends for Tab and no [`keys::Key`] names (the map's listed
/// exception), is `Tab`. `None`: a byte no key delivers.
pub(super) fn spelling(k: &KeyIn) -> Option<(String, bool)> {
    match *k {
        KeyIn::Host { name, text } => Some((name.to_string(), text)),
        KeyIn::Ring(0x09) => Some(("Tab".to_string(), false)),
        KeyIn::Ring(b) => Some(match keys::ring_key(b)? {
            (keys::Key::Char(c), 0) => (c.to_string(), true),
            (keys::Key::Named(n), 0) => (keys::NAMED.iter().find(|x| x.0 == n)?.1.to_string(), false),
            (keys::Key::Char(c), keys::CTRL) => (format!("Ctrl+{c}"), false),
            (keys::Key::Named(n), keys::CTRL) => (format!("Ctrl+{}", keys::NAMED.iter().find(|x| x.0 == n)?.1), false),
            _ => return None,
        }),
    }
}

/// While the help shows (`None` while hidden): the pointer's buttons (a press is taken and begins nothing; its release, or a
/// click from a surface that sends no buttons, dismisses the help, not applied) and the typing (a typed character narrows
/// the query, BackSpace widens it, Return / KP_Enter or a chord dismisses); every other input `None` (Escape and `?` reach
/// the key road's [`super::Route::Dismiss`]). A ring byte types through the same arms, named by [`spelling`].
///
/// THE ONE BEHAVIOUR: the kernel band today dismisses on any key and has no query and no pointer arm; the host's is the one
/// behaviour, pinned by the host tests `striahelpsearchlive_typing_narrows_backspace_widens`,
/// `striahelpsearchlive_no_match_keeps_the_filter`, `striahelpsearchlive_escape_and_question_close` and the SR744 pointer
/// pins (`nle5dkeyshelp_*`).
pub fn help_input(ev: &Event, st: &mut State, hs: &mut HelpState, t: &HelpTable) -> Option<HelpAct> {
    if !hs.shown {
        return None;
    }
    let k = match ev.input? {
        Input::Press { .. } => {
            st.buttons = true;
            return Some(HelpAct::Taken(false));
        }
        Input::Release { .. } => {
            hs.shown = false;
            return Some(HelpAct::Taken(true));
        }
        Input::Click { .. } if !st.buttons => {
            hs.shown = false;
            return Some(HelpAct::Taken(true));
        }
        Input::Key(k) => k,
        _ => return None,
    };
    let (name, text) = spelling(&k)?;
    if !text && name == "BackSpace" {
        let Some(q) = hs.query.as_mut() else { return Some(HelpAct::Taken(false)) };
        q.pop();
        if q.is_empty() {
            hs.query = None;
        }
        return Some(HelpAct::Taken(true));
    }
    if !text && (matches!(name.as_str(), "Return" | "KP_Enter") || (name.split('+').any(|m| matches!(m, "Ctrl" | "Alt" | "Meta" | "Super")) && !name.rsplit('+').next().is_some_and(|last| ["Shift_", "Control_", "Alt_", "Meta_", "Super_"].iter().any(|p| last.starts_with(p))))) {
        hs.shown = false;
        return Some(HelpAct::Taken(true));
    }
    if text && name != "?" && name.chars().count() == 1 && name.chars().all(|c| !c.is_control() && !keys::appkit_private(c)) {
        let q = format!("{}{}", hs.query.as_deref().unwrap_or(""), name);
        if help_filter(t.rows(), &q).is_empty() {
            return Some(HelpAct::Refused(no_match_note(&q)));
        }
        hs.query = Some(q);
        return Some(HelpAct::Taken(true));
    }
    None
}

#[cfg(test)]
pub(crate) mod facehelp_tests {
    use super::super::{route, Mods, Route, Surfaces, KEYS};
    use super::*;

    fn table() -> HelpTable {
        HelpTable::host(KEYS)
    }
    fn ev(input: Input<'_>) -> Event<'_> {
        Event { input: Some(input), from: Surfaces::default() }
    }
    fn text(t: &str) -> Event<'_> {
        ev(Input::Key(KeyIn::Host { name: t, text: true }))
    }
    fn key(k: &str) -> Event<'_> {
        ev(Input::Key(KeyIn::Host { name: k, text: false }))
    }
    /// `?` through the key road: hidden it is the word `help` (the toggle), shown a dismiss.
    fn question(hs: &mut HelpState) {
        match route("help", hs.shown) {
            Some(Route::Verb("help")) => hs.toggle(),
            Some(Route::Dismiss) => hs.hide(),
            r => panic!("{r:?}"),
        }
    }

    /// striahelpsearchlive_typing_narrows_backspace_widens through the core: `?` shows it, `sli` narrows the rows, three
    /// BackSpace widen back to the whole table, a fourth is taken with nothing to repaint; `?` then dismisses.
    #[test]
    fn facehelp_typing_narrows_and_question_dismisses() {
        let (t, mut st, mut hs) = (table(), State::default(), HelpState::default());
        question(&mut hs);
        assert_eq!((hs.shown, hs.query.as_deref()), (true, None));
        for c in ["s", "l", "i"] {
            assert_eq!(help_input(&text(c), &mut st, &mut hs, &t), Some(HelpAct::Taken(true)), "{c}");
        }
        assert_eq!(hs.query.as_deref(), Some("sli"));
        assert_eq!(hs.rows(&t), help_filter(t.rows(), "sli"));
        assert!(hs.rows(&t).len() < t.rows().len() && !hs.rows(&t).is_empty());
        for _ in 0..3 {
            assert_eq!(help_input(&key("BackSpace"), &mut st, &mut hs, &t), Some(HelpAct::Taken(true)));
        }
        assert_eq!((hs.shown, hs.query.as_deref(), hs.rows(&t)), (true, None, t.rows().to_vec()));
        assert_eq!(help_input(&key("BackSpace"), &mut st, &mut hs, &t), Some(HelpAct::Taken(false)), "no query: taken, nothing to repaint");
        assert_eq!(help_input(&text("?"), &mut st, &mut hs, &t), None, "`?` is the key road's");
        question(&mut hs);
        assert!(!hs.shown);
    }

    /// striahelpsearchlive_no_match_keeps_the_filter: `slip` then `z` is refused by name, `slip` kept.
    #[test]
    fn facehelp_no_match_keeps_the_filter() {
        let (t, mut st, mut hs) = (table(), State::default(), HelpState::default());
        hs.toggle();
        for c in ["s", "l", "i", "p"] {
            assert_eq!(help_input(&text(c), &mut st, &mut hs, &t), Some(HelpAct::Taken(true)));
        }
        assert_eq!(help_input(&text("z"), &mut st, &mut hs, &t), Some(HelpAct::Refused("help: no key matches \"slipz\"".to_string())));
        assert_eq!((hs.shown, hs.query.as_deref()), (true, Some("slip")));
    }

    /// SR10219 ruling 3: Return, KP_Enter and a chord dismiss, unapplied; a bare modifier and Shift alone do not.
    #[test]
    fn facehelp_enter_and_chords_dismiss() {
        let t = table();
        for k in ["Return", "KP_Enter", "Ctrl+x", "Alt+Left", "Meta+z", "Ctrl+Shift+z"] {
            let (mut st, mut hs) = (State::default(), HelpState { shown: true, query: Some("s".into()) });
            assert_eq!(help_input(&key(k), &mut st, &mut hs, &t), Some(HelpAct::Taken(true)), "{k}");
            assert!(!hs.shown, "{k}");
        }
        for k in ["Shift_L", "Ctrl+Control_L", "Escape", "Left"] {
            let (mut st, mut hs) = (State::default(), HelpState { shown: true, query: None });
            assert_eq!(help_input(&key(k), &mut st, &mut hs, &t), None, "{k}");
            assert!(hs.shown, "{k}");
        }
    }

    /// SR744: while shown a press is taken and begins nothing (the surface sends buttons), its release dismisses; a
    /// click-only click dismisses, a click from a button surface is not taken. Unknown mods equal Known(0) at the press.
    #[test]
    fn facehelp_pointer_while_shown() {
        let t = table();
        for mods in [Mods::Known(0), Mods::Unknown] {
            let (mut st, mut hs) = (State::default(), HelpState { shown: true, query: None });
            assert_eq!(help_input(&ev(Input::Press { x: 10.0, y: 10.0, mods }), &mut st, &mut hs, &t), Some(HelpAct::Taken(false)));
            assert!(st.buttons && hs.shown && st.drag.is_none());
            assert_eq!(help_input(&ev(Input::Click { x: 10.0, y: 10.0 }), &mut st, &mut hs, &t), None);
            assert_eq!(help_input(&ev(Input::Release { x: 10.0, y: 10.0, mods }), &mut st, &mut hs, &t), Some(HelpAct::Taken(true)));
            assert!(!hs.shown);
        }
        let (mut st, mut hs) = (State::default(), HelpState { shown: true, query: None });
        assert_eq!(help_input(&ev(Input::Click { x: 1.0, y: 1.0 }), &mut st, &mut hs, &t), Some(HelpAct::Taken(true)));
        assert!(!hs.shown);
        assert_eq!(help_input(&ev(Input::Click { x: 1.0, y: 1.0 }), &mut st, &mut hs, &t), None, "hidden: nothing");
    }

    /// `help <q>`: shown with the query; no match refused, untouched; a blank query is the toggle; bare `help` and `helpx`
    /// are not this road. The bar field's word.
    #[test]
    fn facehelp_search_word() {
        let t = table();
        let mut hs = HelpState::default();
        assert_eq!(help_search(&mut hs, &t, "help slip"), Some(Searched::Shown));
        assert_eq!((hs.shown, hs.query.as_deref()), (true, Some("slip")));
        let mut hs2 = HelpState::default();
        assert_eq!(help_search(&mut hs2, &t, "help zzzq"), Some(Searched::Refused(no_match_note("zzzq"))));
        assert_eq!(hs2, HelpState::default());
        assert_eq!(help_search(&mut hs2, &t, "help  "), Some(Searched::Toggle));
        assert_eq!(help_search(&mut hs2, &t, "help"), None);
        assert_eq!(help_search(&mut hs2, &t, "helpx"), None);
        assert_eq!((help_field_word("  "), help_field_word(" slip ")), ("help".to_string(), "help slip".to_string()));
        assert_eq!(hs.query_line().as_deref(), Some("find: slip_"));
        hs.toggle();
        assert_eq!((hs.shown, hs.query_line()), (false, None));
    }

    /// The kernel shows the help with no query: the core road gives exactly today's rows (`ring_help_rows`).
    #[test]
    fn facehelp_kernel_no_query() {
        let mut hs = HelpState::default();
        hs.toggle();
        for pred in [&(|_| true) as &dyn Fn(u8) -> bool, &|b| b != 0x1D && b != 0x1C] {
            assert_eq!(hs.rows(&HelpTable::ring(pred)), super::super::ring_help_rows(pred));
        }
    }

    /// The ring arm (the seat's condition a): a printable byte narrows exactly as its host text, BackSpace 0x08 widens,
    /// Return 0x0A and a Ctrl chord dismiss, Escape 0x1B and `?` go to the key road, a byte no key sends is not taken.
    #[test]
    fn facehelp_ring_bytes_type_as_host_keys() {
        let t = table();
        let ring = |b: u8| ev(Input::Key(KeyIn::Ring(b)));
        let (mut st, mut hs) = (State::default(), HelpState { shown: true, query: None });
        for b in *b"sli" {
            assert_eq!(help_input(&ring(b), &mut st, &mut hs, &t), Some(HelpAct::Taken(true)));
        }
        assert_eq!(hs.query.as_deref(), Some("sli"));
        assert_eq!(help_input(&ring(0x08), &mut st, &mut hs, &t), Some(HelpAct::Taken(true)));
        assert_eq!(hs.query.as_deref(), Some("sl"));
        assert_eq!(help_input(&ring(b'?'), &mut st, &mut hs, &t), None);
        assert_eq!(help_input(&ring(0x1B), &mut st, &mut hs, &t), None);
        assert_eq!(help_input(&ring(0xFF), &mut st, &mut hs, &t), None);
        assert_eq!(help_input(&ring(0x1A), &mut st, &mut hs, &t), Some(HelpAct::Taken(true)), "Ctrl+z dismisses");
        assert!(!hs.shown);
        let mut hs = HelpState { shown: true, query: None };
        assert_eq!(help_input(&ring(0x0A), &mut st, &mut hs, &t), Some(HelpAct::Taken(true)));
        assert!(!hs.shown);
    }

    /// A host message as the two host fns read it (the reference's input).
    #[derive(Clone, Copy, Debug)]
    pub(crate) enum Msg {
        Button(bool),
        Click,
        Key(&'static str),
        Text(&'static str),
        Other,
    }

    /// The reference: stria nle_face.rs `help_input` then `help_type_input` at 0274a9afb, transcribed over [`Msg`] (the
    /// `appkit_private` and chord predicates verbatim).
    pub(crate) fn reference(m: Msg, buttons: &mut bool, help: &mut bool, query: &mut Option<String>, rows: &[(String, &'static str)]) -> Option<HelpAct> {
        if !*help {
            return None;
        }
        match m {
            Msg::Button(true) => {
                *buttons = true;
                return Some(HelpAct::Taken(false));
            }
            Msg::Button(false) => {
                *help = false;
                return Some(HelpAct::Taken(true));
            }
            Msg::Click if !*buttons => {
                *help = false;
                return Some(HelpAct::Taken(true));
            }
            _ => {}
        }
        match m {
            Msg::Key(k) if k == "BackSpace" => {
                let Some(q) = query.as_mut() else { return Some(HelpAct::Taken(false)) };
                q.pop();
                if q.is_empty() {
                    *query = None;
                }
                Some(HelpAct::Taken(true))
            }
            Msg::Key(k) if matches!(k, "Return" | "KP_Enter") || (k.split('+').any(|m| matches!(m, "Ctrl" | "Alt" | "Meta" | "Super")) && !k.rsplit('+').next().is_some_and(|last| ["Shift_", "Control_", "Alt_", "Meta_", "Super_"].iter().any(|p| last.starts_with(p)))) => {
                *help = false;
                Some(HelpAct::Taken(true))
            }
            Msg::Text(t) if t != "?" && t.chars().count() == 1 && t.chars().all(|c| !c.is_control() && !keys::appkit_private(c)) => {
                let q = format!("{}{}", query.as_deref().unwrap_or(""), t);
                if help_filter(rows, &q).is_empty() {
                    return Some(HelpAct::Refused(no_match_note(&q)));
                }
                *query = Some(q);
                Some(HelpAct::Taken(true))
            }
            _ => None,
        }
    }

    /// THE TABLE: every Input variant x shown / hidden x query none / `s` x buttons off / on: `help_input` equals the host
    /// reference in its answer and the state it leaves.
    #[test]
    fn facehelp_input_table() {
        let t = table();
        let cases: Vec<(Input, Msg)> = alloc::vec![
            (Input::Key(KeyIn::Host { name: "BackSpace", text: false }), Msg::Key("BackSpace")),
            (Input::Key(KeyIn::Host { name: "Return", text: false }), Msg::Key("Return")),
            (Input::Key(KeyIn::Host { name: "KP_Enter", text: false }), Msg::Key("KP_Enter")),
            (Input::Key(KeyIn::Host { name: "Ctrl+x", text: false }), Msg::Key("Ctrl+x")),
            (Input::Key(KeyIn::Host { name: "Shift_L", text: false }), Msg::Key("Shift_L")),
            (Input::Key(KeyIn::Host { name: "Escape", text: false }), Msg::Key("Escape")),
            (Input::Key(KeyIn::Host { name: "s", text: true }), Msg::Text("s")),
            (Input::Key(KeyIn::Host { name: "z", text: true }), Msg::Text("z")),
            (Input::Key(KeyIn::Host { name: "?", text: true }), Msg::Text("?")),
            (Input::Key(KeyIn::Host { name: "\u{7}", text: true }), Msg::Text("\u{7}")),
            (Input::Key(KeyIn::Host { name: "\u{f702}", text: true }), Msg::Text("\u{f702}")),
            (Input::Key(KeyIn::Host { name: "ab", text: true }), Msg::Text("ab")),
            (Input::Key(KeyIn::Ring(b's')), Msg::Text("s")),
            (Input::Key(KeyIn::Ring(0x08)), Msg::Key("BackSpace")),
            (Input::Key(KeyIn::Ring(0x0A)), Msg::Key("Return")),
            (Input::Key(KeyIn::Ring(0x18)), Msg::Key("Ctrl+x")),
            (Input::Key(KeyIn::Ring(0x1B)), Msg::Key("Escape")),
            (Input::Key(KeyIn::Ring(b'?')), Msg::Text("?")),
            (Input::Press { x: 5.0, y: 5.0, mods: Mods::Known(0) }, Msg::Button(true)),
            (Input::Press { x: 5.0, y: 5.0, mods: Mods::Unknown }, Msg::Button(true)),
            (Input::Release { x: 5.0, y: 5.0, mods: Mods::Known(0) }, Msg::Button(false)),
            (Input::Click { x: 5.0, y: 5.0 }, Msg::Click),
            (Input::Move { x: 5.0, y: 5.0 }, Msg::Other),
            (Input::Scroll { dy: 1.0 }, Msg::Other),
            (Input::Resize { w: 9, h: 9 }, Msg::Other),
        ];
        let mut n = 0;
        for (input, m) in cases {
            for shown in [false, true] {
                for q in [None, Some("s")] {
                    for b in [false, true] {
                        let (mut st, mut hs) = (State { buttons: b, ..State::default() }, HelpState { shown, query: q.map(String::from) });
                        let (mut rb, mut rh, mut rq) = (b, shown, q.map(String::from));
                        let got = help_input(&ev(input), &mut st, &mut hs, &t);
                        let want = reference(m, &mut rb, &mut rh, &mut rq, t.rows());
                        assert_eq!((got, st.buttons, hs.shown, hs.query.clone()), (want, rb, rh, rq), "{input:?} shown={shown} q={q:?} buttons={b}");
                        n += 1;
                    }
                }
            }
        }
        assert_eq!(n, 25 * 8);
    }
}
