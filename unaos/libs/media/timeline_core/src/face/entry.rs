// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! The editor face's ENTRY LINE (FACECORE 4c-ii, STRIAFACEENTRY, LEDGER SR1317): its state ([`EntryState`]: the text, the
//! caret, the fired lines, the recall draft, the Tab cycle) and its roads, transcribed from stria nle_face.rs (`entry_open`,
//! `entry_input`, `entry_edit`, `entry_caret_key`, `entry_insert`, `entry_delete`, `entry_recall`, `entry_complete`,
//! `entry_arg_complete`, `entry_hint`, `caret_line` at 0274a9afb): open with a seed text (the `enter ...` words), the caret
//! and edit keys, recall, Tab completion, the hint, accept (the line goes to the face's ONE word road as one word) and cancel.
//!
//! CHARTER: Stria — shared-core. A child of [`super`] (the face core both Stria faces run). The seed rule is
//! [`super::entry_text`]; the first word completes over [`super::VERBS`]. The face's argument VOCABULARY (its export formats,
//! timecode units, rates, usage lines, a dialog's offer) enters through ONE trait, [`EntryFacts`]; its defaults are a face
//! with no vocabulary of its own. A UnaOS input ring byte types through the same arms as the host key it names
//! ([`super::help::spelling`]). PAINT is the face's (the message row's [`EntryState::line`], the hint after it).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::help::spelling;
use super::{entry_text, Event, Input, VERBS};
use crate::keys::{appkit_name, appkit_private};
use crate::Timeline;

/// STRIAENTRYMORE (SR9118): how many fired lines the entry keeps.
pub const ENTRY_HIST: usize = 16;
/// STRIAENTRYHINT (SR9193): how many candidates the hint names after their count.
pub const ENTRY_HINT_SHOWN: usize = 3;

/// The entry line's state (STRIAGOTOMORE SR9097: the open line's text, `None` closed; STRIAENTRYMORE SR9118: the caret, the
/// fired-line history and the Tab cycle; face-owned, never saved). A value BESIDE [`super::State`] (which is `Copy`): the host
/// face holds it as `Face::entry` (its document reopen carries it without the open text); the on-UnaOS face (the kernel
/// Player's EDL band) has no entry line yet and would hold one per open EDL beside its `face` (the bench), STRIA.ELF later.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntryState {
    /// The open line's text; `None` while closed.
    pub text: Option<String>,
    /// The caret as a char index into the line; `None` at the end.
    pub caret: Option<usize>,
    /// The fired lines, oldest first.
    pub hist: Vec<String>,
    /// While recalling: the recalled index and the draft the first Up kept.
    pub back: Option<(usize, String)>,
    /// While Tab cycles: the typed prefix and the match index shown.
    pub tab: Option<(String, usize)>,
}

impl EntryState {
    /// A KEYS action `enter <text>` opens the line holding `<text> `; `enter` opens it empty ([`entry_text`]). `None` for any
    /// other action.
    pub fn open(&mut self, act: &str) -> Option<bool> {
        self.text = Some(entry_text(act)?);
        Some(true)
    }
    /// The line as the message row shows it: `<text>_` with the caret at the end, `<before>|<after>` inside; `None` closed.
    pub fn line(&self) -> Option<String> {
        self.text.as_deref().map(|e| caret_line(e, self.caret))
    }
    /// The caret as a char index (the line's length at the end); 0 while closed.
    pub fn caret(&self) -> usize {
        let n = self.text.as_deref().map_or(0, |e| e.chars().count());
        self.caret.unwrap_or(n).min(n)
    }
    /// The typed text inserted at the caret (control and AppKit private-use chars dropped); true when the line changed.
    pub fn insert(&mut self, t: &str) -> bool {
        let add: String = t.chars().filter(|&c| !c.is_control() && !appkit_private(c)).collect();
        let Some(e) = self.text.as_mut() else { return false };
        if add.is_empty() {
            return false;
        }
        let n = e.chars().count();
        match self.caret {
            Some(c) if c < n => {
                let b = byte_at(e, c);
                e.insert_str(b, &add);
                self.caret = Some(c + add.chars().count());
            }
            _ => e.push_str(&add),
        }
        self.back = None;
        true
    }
}

/// The face's PLATFORM facts the entry line's vocabulary asks (STRIAWORDROAD B, LEDGER SR1346: the vocabulary itself, which
/// word takes what and its usage lines, is the core's, [`super::vocab`]). Every method defaults to a face with no exporter
/// and no dialog (the kernel Player today, [`NoVocab`]): no export words, no AAC rates, no export usage, no offer. The host
/// face answers from its exporter's tables (its video formats, `nle_export`'s audio words and rates) and its Seq File offer.
pub trait EntryFacts {
    /// `export`'s argument words: the exporter's video formats, audio words and `--all`, in its parser's order.
    fn export_words(&self, _tl: &Timeline) -> Vec<String> {
        Vec::new()
    }
    /// The `aac:<k>` rates the exporter names for `tl` (its default, its presets', the document's saved presets'), ascending.
    fn aac_rates(&self, _tl: &Timeline) -> Vec<String> {
        Vec::new()
    }
    /// The exporter's AAC rate for a bare `aac` (kb/s).
    fn default_aac_kbps(&self) -> Option<u32> {
        None
    }
    /// `export`'s usage line (the exporter's formats and words).
    fn export_usage(&self) -> Option<String> {
        None
    }
    /// A note the face shows while the open line is exactly `line` (the host: the Seq File offer's run).
    fn offer(&self, _line: &str) -> Option<String> {
        None
    }
}

/// A face with no vocabulary of its own ([`EntryFacts`]'s defaults).
pub struct NoVocab;
impl EntryFacts for NoVocab {}

/// What the entry line took ([`entry_input`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entered {
    /// Taken (`true`: repaint).
    Taken(bool),
    /// Return fired the line (closed, trimmed, non-empty): the face runs it through its word road (repaint).
    Accept(String),
    /// Escape closed the line (repaint); the face drops a held header (SR10040).
    Cancelled,
}

/// The refusal of an accepted line the face's word road does not take.
pub fn not_a_word_note(line: &str) -> String {
    format!("{line}: not a face word")
}

/// While the line is open (`None` while closed, and for every input that is not a key): the typed text inserted at the
/// caret; Left / Right / Home / End (and their keypad names) move the caret, Delete and BackSpace remove a char, Up / Down
/// recall the fired lines, Tab completes (the first word over [`VERBS`], an argument over [`super::vocab::arg_matches`]; a repeated
/// Tab cycles), Return fires the line ([`Entered::Accept`], pushed on the history first), Escape closes it
/// ([`Entered::Cancelled`]); any other key is taken and ignored. A ring byte is the host key it names
/// ([`super::help::spelling`]: Tab is 0x09); a byte no key delivers is an other key.
///
/// THE ONE BEHAVIOUR: the kernel Player has no entry line (ABSENT); pinned by the host tests `striaentrymore_*`,
/// `striagotomore_chords_open_the_entry_line`, `striaentryargs_*`.
pub fn entry_input(ev: &Event, es: &mut EntryState, facts: &dyn EntryFacts, tl: &Timeline) -> Option<Entered> {
    es.text.as_ref()?;
    let Some(Input::Key(k)) = ev.input else { return None };
    let Some((name, text)) = spelling(&k) else { return Some(Entered::Taken(false)) };
    if text {
        es.tab = None;
        let mut cs = name.chars();
        if let (Some(c), None) = (cs.next(), cs.next()) {
            if appkit_private(c) {
                return Some(Entered::Taken(appkit_name(c).and_then(|k| caret_key(es, k)).unwrap_or(false)));
            }
        }
        return Some(Entered::Taken(es.insert(&name)));
    }
    if name != "Tab" {
        es.tab = None;
    }
    Some(match name.as_str() {
        "Return" | "KP_Enter" => {
            let owned = es.text.take().unwrap_or_default();
            let line = owned.trim().to_string();
            if !line.is_empty() && es.hist.last() != Some(&line) {
                es.hist.push(line.clone());
                if es.hist.len() > ENTRY_HIST {
                    es.hist.remove(0);
                }
            }
            es.caret = None;
            es.back = None;
            if line.is_empty() { Entered::Taken(true) } else { Entered::Accept(line) }
        }
        "Escape" => {
            es.caret = None;
            es.back = None;
            es.text = None;
            Entered::Cancelled
        }
        "Tab" => Entered::Taken(complete(es, facts, tl)),
        k => match caret_key(es, k) {
            Some(r) => Entered::Taken(r),
            None if k == "BackSpace" => Entered::Taken(delete(es, true)),
            None => Entered::Taken(false),
        },
    })
}

/// Left / Right / Home / End move the caret, Delete removes the char at it, Up / Down recall; true when the line or the caret
/// changed. `None` for any other key.
fn caret_key(es: &mut EntryState, k: &str) -> Option<bool> {
    let n = es.text.as_deref()?.chars().count();
    let at = es.caret.unwrap_or(n).min(n);
    let to = match k {
        "Left" | "KP_Left" => at.saturating_sub(1),
        "Right" | "KP_Right" => (at + 1).min(n),
        "Home" | "KP_Home" => 0,
        "End" | "KP_End" => n,
        "Delete" | "KP_Delete" => return Some(delete(es, false)),
        "Up" | "KP_Up" => return Some(recall(es, true)),
        "Down" | "KP_Down" => return Some(recall(es, false)),
        _ => return None,
    };
    es.caret = (to < n).then_some(to);
    Some(to != at)
}

/// BackSpace (`before`) removes the char before the caret, Delete the char at it; true when one was removed.
fn delete(es: &mut EntryState, before: bool) -> bool {
    let Some(e) = es.text.as_mut() else { return false };
    let n = e.chars().count();
    let at = es.caret.unwrap_or(n).min(n);
    let gone = if before { at.checked_sub(1) } else { (at < n).then_some(at) };
    let Some(g) = gone else { return false };
    let b = byte_at(e, g);
    e.remove(b);
    es.caret = (g + 1 < n).then_some(g);
    es.back = None;
    true
}

/// Up (`older`) / Down through the fired lines; Down past the newest restores the draft. True when the line changed.
fn recall(es: &mut EntryState, older: bool) -> bool {
    let Some(cur) = es.text.as_mut() else { return false };
    let next = match (es.back.as_ref().map(|b| b.0), older) {
        (None, true) => es.hist.len().checked_sub(1),
        (None, false) => return false,
        (Some(0), true) => return false,
        (Some(i), true) => Some(i - 1),
        (Some(i), false) => (i + 1 < es.hist.len()).then_some(i + 1),
    };
    match next {
        Some(i) => {
            let draft = es.back.take().map_or_else(|| cur.clone(), |b| b.1);
            *cur = es.hist[i].clone();
            es.back = Some((i, draft));
        }
        None => {
            let Some((_, draft)) = es.back.take() else { return false };
            *cur = draft;
        }
    }
    es.caret = None;
    true
}

/// Tab: an argument under the caret completes ([`arg_complete`]); else the line (no whitespace in it) completes to the first
/// VERBS word it starts, a repeated Tab cycling the matches. False with a space in the line or no match.
fn complete(es: &mut EntryState, facts: &dyn EntryFacts, tl: &Timeline) -> bool {
    if let Some(r) = arg_complete(es, facts, tl) {
        return r;
    }
    let Some(cur) = es.text.as_mut() else { return false };
    let (prefix, i) = match es.tab.take() {
        Some((p, i)) => (p, i + 1),
        None if cur.contains(char::is_whitespace) => return false,
        None => (cur.clone(), 0),
    };
    let m = verb_matches(&prefix);
    if m.is_empty() {
        return false;
    }
    let i = i % m.len();
    *cur = m[i].to_string();
    es.tab = Some((prefix, i));
    es.caret = None;
    es.back = None;
    true
}

/// STRIAENTRYARGS (SR9141): a Tab with the caret past the first word: the word under it completes through
/// [`super::vocab::arg_matches`] (the prefix is the word up to the caret, the whole word replaced; a repeated Tab cycles and wraps).
/// `None` while the text before the caret has no whitespace (the VERBS completion runs).
fn arg_complete(es: &mut EntryState, facts: &dyn EntryFacts, tl: &Timeline) -> Option<bool> {
    let e = es.text.as_deref()?;
    let n = e.chars().count();
    let at = es.caret.unwrap_or(n).min(n);
    if !e[..byte_at(e, at)].contains(char::is_whitespace) {
        return None;
    }
    let (s, end, before) = word_at(e, at);
    let (prefix, i) = match es.tab.take() {
        Some((p, i)) => (p, i + 1),
        None => (e.chars().skip(s).take(at - s).collect::<String>(), 0),
    };
    let Some(&verb) = before.first() else { return Some(false) };
    let m = super::vocab::arg_matches(tl, facts, verb, before.len() - 1, &prefix); // STRIAWORDROAD B (SR1346): the core's vocabulary
    if m.is_empty() {
        return Some(false);
    }
    let i = i % m.len();
    let line = format!("{}{}{}", &e[..byte_at(e, s)], m[i], &e[byte_at(e, end)..]);
    let caret = s + m[i].chars().count();
    let len = line.chars().count();
    es.text = Some(line);
    es.caret = (caret < len).then_some(caret);
    es.tab = Some((prefix, i));
    es.back = None;
    Some(true)
}

/// STRIAENTRYHINT (SR9193): what the word under the caret can be: the face's offer for exactly this line first; for the first
/// word its usage line, else the count and first [`ENTRY_HINT_SHOWN`] VERBS words it starts; for an argument the count and
/// first values ([`super::vocab::arg_matches`]), else the face's argument hint, else the verb's usage. `None` while closed, blank, or
/// nothing is known.
pub fn entry_hint(es: &EntryState, facts: &dyn EntryFacts, tl: &Timeline) -> Option<String> {
    if let Some(h) = es.text.as_deref().and_then(|l| facts.offer(l)) {
        return Some(h);
    }
    let e = es.text.as_deref().filter(|e| !e.trim().is_empty())?;
    let n = e.chars().count();
    let at = es.caret.unwrap_or(n).min(n);
    let (s, _, before) = word_at(e, at);
    let prefix = match &es.tab {
        Some((p, _)) => p.clone(),
        None => e.chars().skip(s).take(at - s).collect::<String>(),
    };
    let Some(&verb) = before.first() else {
        let first = e.split_whitespace().next().unwrap_or("");
        return super::vocab::entry_usage(facts, first).or_else(|| hint_list(&verb_matches(&prefix)));
    };
    let m = super::vocab::arg_matches(tl, facts, verb, before.len() - 1, &prefix);
    hint_list(&m).or_else(|| super::vocab::aac_rate_hint(facts, verb, before.len() - 1, &prefix)).or_else(|| super::vocab::entry_usage(facts, verb))
}

/// `<count>: <the first ENTRY_HINT_SHOWN, space-separated>`; `None` when there are none.
fn hint_list<S: AsRef<str>>(m: &[S]) -> Option<String> {
    if m.is_empty() {
        return None;
    }
    let first: Vec<&str> = m.iter().take(ENTRY_HINT_SHOWN).map(|s| s.as_ref()).collect();
    Some(format!("{}: {}", m.len(), first.join(" ")))
}

/// The VERBS words starting with `prefix`, in VERBS order (an empty prefix: all of them).
pub fn verb_matches(prefix: &str) -> Vec<&'static str> {
    VERBS.iter().copied().filter(|v| v.starts_with(prefix)).collect()
}

/// The entry line as the message row shows it: `<text>_` with the caret at the end, `<before>|<after>` inside.
pub fn caret_line(e: &str, caret: Option<usize>) -> String {
    match caret {
        Some(c) if c < e.chars().count() => {
            let b = byte_at(e, c);
            format!("{}|{}", &e[..b], &e[b..])
        }
        _ => format!("{e}_"),
    }
}

/// The byte offset of char index `ci` in `s` (`s.len()` past the end).
pub fn byte_at(s: &str, ci: usize) -> usize {
    s.char_indices().nth(ci).map_or(s.len(), |(b, _)| b)
}

/// The word under char index `caret` of `e`: its start and end char indices (from after the last whitespace before the caret
/// to the next whitespace or the end) and the words before it.
pub fn word_at(e: &str, caret: usize) -> (usize, usize, Vec<&str>) {
    let cs: Vec<char> = e.chars().collect();
    let at = caret.min(cs.len());
    let s = cs[..at].iter().rposition(|c| c.is_whitespace()).map_or(0, |i| i + 1);
    let end = cs[at..].iter().position(|c| c.is_whitespace()).map_or(cs.len(), |i| at + i);
    (s, end, e[..byte_at(e, s)].split_whitespace().collect())
}

#[cfg(test)]
mod faceentry_tests {
    use super::super::help::facehelp_tests::{reference as help_reference, Msg};
    use super::super::{help_input, HelpAct, HelpState, HelpTable, KeyIn, Mods, State, Surfaces, KEYS};
    use super::*;
    use crate::keys;

    fn ev(input: Input<'_>) -> Event<'_> {
        Event { input: Some(input), from: Surfaces::default() }
    }
    fn host(es: &mut EntryState, tl: &Timeline, k: &str, text: bool) -> Option<Entered> {
        entry_input(&ev(Input::Key(KeyIn::Host { name: k, text })), es, &NoVocab, tl)
    }
    fn ring(es: &mut EntryState, tl: &Timeline, b: u8) -> Option<Entered> {
        assert!(keys::ring_key(b).is_some() || b == 0x09, "{b:#04x}: a byte the fold sends");
        entry_input(&ev(Input::Key(KeyIn::Ring(b))), es, &NoVocab, tl)
    }

    /// striaentrymore_tab_completes_verbs through the core, then the same line by ring bytes alone: `enter`, `got`, Tab ->
    /// `goto`, ` 4`, Return -> `Accept("goto 4")` (the face's word road seeks: the host test pins playhead 4). `enter goto`
    /// seeds `goto `; `1`; Tab with a space is refused; Return -> `Accept("goto 1")`.
    #[test]
    fn faceentry_goto_opened_typed_completed_accepted() {
        let tl = Timeline::new(25);
        let mut es = EntryState::default();
        assert_eq!(es.open("enter"), Some(true));
        for c in ["g", "o", "t"] {
            assert_eq!(host(&mut es, &tl, c, true), Some(Entered::Taken(true)));
        }
        assert_eq!(host(&mut es, &tl, "Tab", false), Some(Entered::Taken(true)));
        assert_eq!(es.text.as_deref(), Some("goto"));
        assert_eq!(host(&mut es, &tl, " 4", true), Some(Entered::Taken(true)));
        assert_eq!(host(&mut es, &tl, "Return", false), Some(Entered::Accept("goto 4".into())));
        assert_eq!((es.text.clone(), es.hist.clone()), (None, alloc::vec!["goto 4".to_string()]));
        let mut rs = EntryState::default();
        rs.open("enter");
        for b in *b"got" {
            ring(&mut rs, &tl, b);
        }
        assert_eq!(ring(&mut rs, &tl, 0x09), Some(Entered::Taken(true)));
        for b in *b" 4" {
            ring(&mut rs, &tl, b);
        }
        assert_eq!(ring(&mut rs, &tl, 0x0A), Some(Entered::Accept("goto 4".into())), "the ring drive is the host drive");
        assert_eq!(rs, es);
        let mut es = EntryState::default();
        es.open("enter goto");
        assert_eq!(es.text.as_deref(), Some("goto "));
        host(&mut es, &tl, "1", true);
        assert_eq!(host(&mut es, &tl, "Tab", false), Some(Entered::Taken(false)), "a line with a space is not completed");
        assert_eq!(host(&mut es, &tl, "Return", false), Some(Entered::Accept("goto 1".into())));
        assert_eq!(es.open("cancel"), None);
    }

    /// Escape closes the line (`Cancelled`) and resets only its caret / recall; the fired lines stay; nothing else is held.
    #[test]
    fn faceentry_escape_cancels_only_the_line() {
        let tl = Timeline::new(25);
        let mut es = EntryState { hist: alloc::vec!["split".into()], ..EntryState::default() };
        es.open("enter goto");
        host(&mut es, &tl, "1", true);
        host(&mut es, &tl, "Left", false);
        host(&mut es, &tl, "Up", false);
        assert!(es.back.is_some());
        assert_eq!(host(&mut es, &tl, "Escape", false), Some(Entered::Cancelled));
        assert_eq!(es, EntryState { hist: alloc::vec!["split".into()], ..EntryState::default() });
        assert_eq!(host(&mut es, &tl, "x", true), None, "closed: nothing");
        assert_eq!(ring(&mut es, &tl, 0x1B), None);
    }

    /// striaentrymore_caret_edits_in_place / _history_recalls_fired_lines: Left, insert, Delete, BackSpace, Home / End; Up
    /// recalls the fired lines oldest-last, Down restores the draft; the message row's `_` / `|`; the arrows by ring byte.
    #[test]
    fn faceentry_caret_and_recall() {
        let tl = Timeline::new(25);
        let mut es = EntryState::default();
        es.open("enter");
        host(&mut es, &tl, "abc", true);
        assert_eq!(es.line().as_deref(), Some("abc_"));
        assert_eq!(ring(&mut es, &tl, 0x1D), Some(Entered::Taken(true)), "Left by its ring byte");
        assert_eq!((es.caret(), es.line().as_deref()), (2, Some("ab|c")));
        host(&mut es, &tl, "X", true);
        assert_eq!(es.text.as_deref(), Some("abXc"));
        assert_eq!(ring(&mut es, &tl, 0x7F), Some(Entered::Taken(true)), "Delete");
        assert_eq!(es.text.as_deref(), Some("abX"));
        assert_eq!(ring(&mut es, &tl, 0x08), Some(Entered::Taken(true)), "BackSpace");
        assert_eq!(es.text.as_deref(), Some("ab"));
        assert_eq!(host(&mut es, &tl, "Home", false), Some(Entered::Taken(true)));
        assert_eq!(host(&mut es, &tl, "End", false), Some(Entered::Taken(true)));
        assert_eq!(host(&mut es, &tl, "\u{f702}", true), Some(Entered::Taken(true)), "AppKit Left");
        host(&mut es, &tl, "Return", false);
        es.open("enter");
        host(&mut es, &tl, "cd", true);
        host(&mut es, &tl, "Return", false);
        es.open("enter");
        host(&mut es, &tl, "dr", true);
        assert_eq!(ring(&mut es, &tl, 0x1F), Some(Entered::Taken(true)), "Up");
        assert_eq!(es.text.as_deref(), Some("cd"));
        host(&mut es, &tl, "Up", false);
        assert_eq!(es.text.as_deref(), Some("ab"));
        assert_eq!(host(&mut es, &tl, "Up", false), Some(Entered::Taken(false)), "the oldest");
        host(&mut es, &tl, "Down", false);
        assert_eq!(ring(&mut es, &tl, 0x1E), Some(Entered::Taken(true)), "Down");
        assert_eq!(es.text.as_deref(), Some("dr"), "the draft back");
        assert_eq!(host(&mut es, &tl, "F3", false), Some(Entered::Taken(false)));
        assert_eq!(host(&mut es, &tl, "Return", false), Some(Entered::Accept("dr".into())));
        assert_eq!(es.hist, ["ab", "cd", "dr"]);
    }

    /// A face's platform facts: an offer for one exact line (STRIAWORDROAD B SR1346: the reels and the usage lines are the
    /// core's vocabulary now, read from the timeline and `vocab::ENTRY_USAGE`).
    struct Vocab;
    impl EntryFacts for Vocab {
        fn offer(&self, line: &str) -> Option<String> {
            (line == "seq S /d/").then(|| "run 1 of 2".to_string())
        }
    }

    /// A timeline whose reels are A, AB, B (`size`'s first argument).
    fn reels() -> Timeline {
        let mut tl = Timeline::new(25);
        for r in ["A", "AB", "B"] {
            tl.add_source(r, 10);
        }
        tl
    }

    /// STRIAENTRYARGS / STRIAENTRYHINT: an argument completes and cycles through the face's values; the hint names the
    /// usage first, then the count and first three; the offer wins for its exact line.
    #[test]
    fn faceentry_arg_complete_and_hint() {
        let tl = reels();
        let mut es = EntryState::default();
        es.text = Some("size A".into()); // `enter size A` would seed `size A ` (entry_text adds the space)
        let tab = |es: &mut EntryState| entry_input(&ev(Input::Key(KeyIn::Host { name: "Tab", text: false })), es, &Vocab, &tl);
        assert_eq!(entry_hint(&es, &Vocab, &tl).as_deref(), Some("2: A AB"));
        assert_eq!(tab(&mut es), Some(Entered::Taken(true)));
        assert_eq!(es.text.as_deref(), Some("size A"));
        tab(&mut es);
        assert_eq!(es.text.as_deref(), Some("size AB"));
        tab(&mut es);
        assert_eq!(es.text.as_deref(), Some("size A"), "wraps");
        let mut g = EntryState::default();
        g.open("enter goto");
        assert_eq!(entry_hint(&g, &Vocab, &tl).as_deref(), Some("goto <timecode|frames>"), "the core's goto usage (STRIAWORDROAD B SR1346; was the test face's `goto <tc>`)");
        g.text = Some("seq S /d/".into());
        assert_eq!(entry_hint(&g, &Vocab, &tl).as_deref(), Some("run 1 of 2"));
        g.text = Some("zz".into());
        assert_eq!(entry_hint(&g, &Vocab, &tl), None);
        assert_eq!(entry_hint(&EntryState::default(), &Vocab, &tl), None);
    }

    /// The seat's condition (c): with the defaults (a face with no vocabulary: the kernel today) the first word still
    /// completes over VERBS and hints by count, an argument completes to nothing, the hint falls back to the editor's usage.
    #[test]
    fn faceentry_default_facts() {
        let tl = Timeline::new(25);
        let mut es = EntryState::default();
        es.open("enter");
        host(&mut es, &tl, "spl", true);
        let want = verb_matches("spl");
        assert_eq!(entry_hint(&es, &NoVocab, &tl), Some(format!("{}: {}", want.len(), want.iter().take(ENTRY_HINT_SHOWN).copied().collect::<Vec<_>>().join(" "))));
        assert_eq!(host(&mut es, &tl, "Tab", false), Some(Entered::Taken(true)));
        assert_eq!(es.text.as_deref(), Some(want[0]));
        let mut a = EntryState::default();
        a.text = Some("size A".into());
        assert_eq!(host(&mut a, &tl, "Tab", false), Some(Entered::Taken(false)), "no values: nothing completes");
        assert_eq!(a.text.as_deref(), Some("size A"));
        assert_eq!(entry_hint(&a, &NoVocab, &tl), crate::editor::usage_of("size").map(String::from));
        assert!(entry_hint(&a, &NoVocab, &tl).is_some());
    }

    /// The reference entry road: stria nle_face.rs `entry_input` with `entry_edit` first at 0274a9afb, over [`Msg`]
    /// (the caret / recall / completion bodies are the core's own private fns, whose host numbers the tests above pin).
    fn entry_reference(m: Msg, es: &mut EntryState, tl: &Timeline) -> Option<Entered> {
        es.text.as_ref()?;
        let k = match m {
            Msg::Text(t) => {
                es.tab = None;
                let mut cs = t.chars();
                if let (Some(c), None) = (cs.next(), cs.next()) {
                    if appkit_private(c) {
                        return Some(Entered::Taken(appkit_name(c).and_then(|k| caret_key(es, k)).unwrap_or(false)));
                    }
                }
                return Some(Entered::Taken(es.insert(t)));
            }
            Msg::Key(k) => k,
            _ => return None,
        };
        if k != "Tab" {
            es.tab = None;
        }
        match k {
            "Return" | "KP_Enter" => {
                let line = es.text.as_deref().unwrap_or("").trim().to_string();
                if !line.is_empty() && es.hist.last() != Some(&line) {
                    es.hist.push(line);
                    if es.hist.len() > ENTRY_HIST {
                        es.hist.remove(0);
                    }
                }
                es.caret = None;
                es.back = None;
                let owned = es.text.take().unwrap_or_default();
                let line = owned.trim();
                Some(if line.is_empty() { Entered::Taken(true) } else { Entered::Accept(line.to_string()) })
            }
            "Escape" => {
                es.caret = None;
                es.back = None;
                es.text = None;
                Some(Entered::Cancelled)
            }
            "Tab" => Some(Entered::Taken(complete(es, &NoVocab, tl))),
            _ => match caret_key(es, k) {
                Some(r) => Some(Entered::Taken(r)),
                None if k == "BackSpace" => Some(Entered::Taken(delete(es, true))),
                None => Some(Entered::Taken(false)),
            },
        }
    }

    /// THE TABLE (the Rest row's order: the help's input, then the entry's): every Input variant x entry open / closed x help
    /// shown / hidden: the core walk equals the host reference walk in the answer and in both states.
    #[test]
    fn faceentry_input_table() {
        let (tl, t) = (Timeline::new(25), HelpTable::host(KEYS));
        let cases: Vec<(Input, Msg)> = alloc::vec![
            (Input::Key(KeyIn::Host { name: "BackSpace", text: false }), Msg::Key("BackSpace")),
            (Input::Key(KeyIn::Host { name: "Return", text: false }), Msg::Key("Return")),
            (Input::Key(KeyIn::Host { name: "KP_Enter", text: false }), Msg::Key("KP_Enter")),
            (Input::Key(KeyIn::Host { name: "Ctrl+x", text: false }), Msg::Key("Ctrl+x")),
            (Input::Key(KeyIn::Host { name: "Escape", text: false }), Msg::Key("Escape")),
            (Input::Key(KeyIn::Host { name: "Tab", text: false }), Msg::Key("Tab")),
            (Input::Key(KeyIn::Host { name: "Up", text: false }), Msg::Key("Up")),
            (Input::Key(KeyIn::Host { name: "Left", text: false }), Msg::Key("Left")),
            (Input::Key(KeyIn::Host { name: "Delete", text: false }), Msg::Key("Delete")),
            (Input::Key(KeyIn::Host { name: "s", text: true }), Msg::Text("s")),
            (Input::Key(KeyIn::Host { name: "ab", text: true }), Msg::Text("ab")),
            (Input::Key(KeyIn::Host { name: "?", text: true }), Msg::Text("?")),
            (Input::Key(KeyIn::Host { name: "\u{f702}", text: true }), Msg::Text("\u{f702}")),
            (Input::Key(KeyIn::Ring(b's')), Msg::Text("s")),
            (Input::Key(KeyIn::Ring(0x09)), Msg::Key("Tab")),
            (Input::Key(KeyIn::Ring(0x0A)), Msg::Key("Return")),
            (Input::Key(KeyIn::Ring(0x08)), Msg::Key("BackSpace")),
            (Input::Key(KeyIn::Ring(0x1B)), Msg::Key("Escape")),
            (Input::Key(KeyIn::Ring(0x1D)), Msg::Key("Left")),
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
            for open in [false, true] {
                for shown in [false, true] {
                    let seed = EntryState { text: open.then(|| "goto 1".to_string()), caret: open.then_some(2), hist: alloc::vec!["split".into()], ..EntryState::default() };
                    let (mut st, mut hs, mut es) = (State::default(), HelpState { shown, query: None }, seed.clone());
                    let got: (Option<HelpAct>, Option<Entered>) = match help_input(&ev(input), &mut st, &mut hs, &t) {
                        Some(h) => (Some(h), None),
                        None => (None, entry_input(&ev(input), &mut es, &NoVocab, &tl)),
                    };
                    let (mut rb, mut rh, mut rq, mut re) = (false, shown, None, seed);
                    let want = match help_reference(m, &mut rb, &mut rh, &mut rq, t.rows()) {
                        Some(h) => (Some(h), None),
                        None => (None, entry_reference(m, &mut re, &tl)),
                    };
                    assert_eq!((got, hs.shown, es), (want, rh, re), "{input:?} open={open} shown={shown}");
                    n += 1;
                }
            }
        }
        assert_eq!(n, 26 * 4);
    }
}
