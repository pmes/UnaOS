// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
//! VUGFACE-KEYNAMES (LEDGER SR1468): THE HOST EDGE. Every key the face core handles, from each spelling a host
//! delivers (the GTK name, the AppKit character, the control character a host sends, the GTK / browser alias, the UnaOS
//! ring byte's name), reaches the same action: the same frame and the same field in every state the walk opens. And the
//! modifier bits: a core call given bandy's raw bits is NOT the same call through the edge wherever the values differ,
//! so host bits handed to the core unnoticed fail here.

use bandy::{SMessage, BUTTON_MIDDLE, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_SUPER};
use vug_view::view::{Action, Button, Preset, ALT, CTRL, META, SHIFT};
use vug_view::{keys, Viewer};
use vugface_core::keys::{ring, NAMED};

const HEAD: &str = "vug-doc version=1 lin=1e-6 ang=1e-9\n";

/// The lug of the study tests (a body, a material, one study with a support and a load).
fn lug() -> String {
    format!(
        "{}material m1 of=lug lib=steel-s235\nstudy t1 of=lug h=4 quarter=4\nsupport root study=t1 kind=fixed face=[swept extrude s1l2]\n\
         load pin study=t1 face=[swept extrude h1] bearing=[-2000 0 0]\n",
        body()
    )
}

/// The lug's body alone: no material, no study (the screen's Enter offers the material chooser).
fn body() -> String {
    let r = "sketch s1 o=[0 0 0] z=[0 0 1] x=[1 0 0]\npoint s1a sketch=s1 x=0 y=0\npoint s1b sketch=s1 x=60 y=0\npoint s1c sketch=s1 x=60 y=20\n\
             point s1d sketch=s1 x=0 y=20\nline s1l1 sketch=s1 a=s1a b=s1b\nline s1l2 sketch=s1 a=s1b b=s1c\nline s1l3 sketch=s1 a=s1c b=s1d\nline s1l4 sketch=s1 a=s1d b=s1a\n";
    format!("{HEAD}{r}point h1p sketch=s1 x=10 y=10\ncircle h1 sketch=s1 centre=h1p r=5\nextrude lug sketch=s1 outer=s1l1 dir=[0 0 1] length=2\n")
}

/// The states the walk opens, each by its GTK keys (`@run`: the study the screen left, solved on this thread; `bare`:
/// the body alone): the Save As field holding `ab` (its Return would write `ab.vug`: not walked there); the study
/// screen; the material chooser; a result, and a result paged once; a sketch line tool; the plain view.
const STATES: [(&str, &[&str]); 7] = [
    ("save-as", &["Meta+Shift+s", "a", "b", "Left"]),
    ("study", &["x", "Down"]),
    ("chooser", &["bare", "x", "Return"]),
    ("result", &["x", "r", "@run"]),
    ("result-paged", &["x", "r", "@run", "Page_Down"]),
    ("sketch", &["l"]),
    ("plain", &[]),
];

thread_local! {
    /// The one solved study (`x`, `r`, solved), shared by the result states.
    static SOLVED: std::cell::OnceCell<vug_view::view::View> = const { std::cell::OnceCell::new() };
}

fn opened(state: &[&str]) -> Viewer {
    let text = if state.first() == Some(&"bare") { body() } else { lug() };
    let mut v = Viewer::open_doc(doc_core::read(&text).unwrap(), "lug", (320, 200), Preset::Una).unwrap();
    // A solve is made once (`SOLVED`) and its View cloned: the keys before it went to the core (the window's `r` would
    // start the worker thread); the keys after it go through the window.
    let mut rest = state;
    if let Some(i) = state.iter().position(|k| *k == "@run") {
        v.view = SOLVED.with(|c| {
            c.get_or_init(|| {
                let mut s = Viewer::open_doc(doc_core::read(&text).unwrap(), "lug", (320, 200), Preset::Una).unwrap();
                for k in &state[..i] {
                    let m = &s.model;
                    s.view.key(m, k);
                }
                assert!(s.run_pending_here(), "the study solved");
                s.view
            })
            .clone()
        });
        rest = &state[i + 1..];
    }
    for k in rest.iter().filter(|k| **k != "bare") {
        v.input(&SMessage::BrowserKey((*k).into()));
    }
    v
}

/// What a key did: the frame's pixels, the Save As field (text, caret) and the result's sentence page, which the frame
/// need not show.
fn witness(v: &Viewer) -> (Vec<u8>, Option<(String, usize)>, usize) {
    let px = match v.frame() {
        SMessage::SurfaceBlit { pixels, .. } => pixels,
        _ => unreachable!(),
    };
    (px, v.view.design.journal.save_as.as_ref().map(|f| (f.text.clone(), f.caret)), v.view.study.page)
}

/// Every key the core handles, by its GTK name, with every other spelling a host or the ring delivers for it.
fn spellings(gtk: &str) -> Vec<SMessage> {
    let mut v = vec![];
    if let Some(n) = NAMED.iter().find(|n| n.1 == gtk) {
        if let Some(c) = n.2 {
            v.push(SMessage::BrowserText(c.to_string())); // AppKit: a private-use character arrives as text
        }
        if let Some(b) = n.3 {
            v.push(SMessage::BrowserKey(ring(b).unwrap())); // the UnaOS ring byte's name
        }
    }
    let host: &[&str] = match gtk {
        "BackSpace" => &["\u{7f}", "\u{8}", "Backspace"],
        "Escape" => &["\u{1b}"],
        "Return" => &["\r", "\n", "KP_Enter"],
        "Tab" => &["\t"],
        "Page_Down" => &["Next", "PageDown"],
        "Page_Up" => &["Prior", "PageUp"],
        _ => &[],
    };
    for h in host {
        v.push(SMessage::BrowserKey((*h).into()));
        if h.chars().count() == 1 {
            v.push(SMessage::BrowserText((*h).into()));
        }
    }
    v
}

const CORE_KEYS: [&str; 13] = ["Left", "Right", "Home", "End", "Up", "Down", "BackSpace", "Delete", "Return", "Escape", "Tab", "Page_Down", "Page_Up"];

#[test]
fn vugfacekeynames_every_spelling_reaches_the_same_action() {
    let mut acted = vec![];
    for gtk in CORE_KEYS {
        assert_eq!(keys::name(gtk), gtk, "a GTK name passes the edge as it is");
        let sp = spellings(gtk);
        for (state, keys_in) in STATES {
            if state == "save-as" && gtk == "Return" {
                continue;
            }
            let before = witness(&opened(keys_in));
            let mut by_name = opened(keys_in);
            by_name.input(&SMessage::BrowserKey(gtk.into()));
            let want = witness(&by_name);
            if want != before {
                acted.push((gtk, state));
            }
            for s in &sp {
                let mut v = opened(keys_in);
                v.input(s);
                assert!(witness(&v) == want, "{gtk} in {state}: {s:?} is not the same action as the GTK name");
            }
        }
    }
    // The walk means something: every core key acts in at least one state it opened.
    for gtk in CORE_KEYS {
        assert!(acted.iter().any(|a| a.0 == gtk), "{gtk} acted in no state the walk opened: {acted:?}");
    }
    // The ring names each named key's byte as its GTK name; the host characters name theirs.
    for n in NAMED {
        if let Some(b) = n.3 {
            assert_eq!(ring(b).as_deref(), Some(n.1));
        }
        if let Some(c) = n.2 {
            assert_eq!(keys::name(&c.to_string()), n.1);
        }
    }
    for (h, gtk) in [("\u{7f}", "BackSpace"), ("\u{8}", "BackSpace"), ("\u{1b}", "Escape"), ("\r", "Return"), ("\n", "Return"), ("\t", "Tab"), ("KP_Enter", "Return"), ("Next", "Page_Down"), ("Prior", "Page_Up"), ("Backspace", "BackSpace")] {
        assert_eq!(keys::name(h), gtk, "{h:?}");
    }
    for k in ["e", "Z", "7", "Meta+s", "Meta+Shift+s", "F3", "Shift_L"] {
        assert_eq!(keys::name(k), k, "{k:?} passes as it is");
    }
}

/// THE CLASS: host bits handed straight to the core. For each bandy bit whose value differs from the core's, the core
/// call given the raw bit and the same call through the edge ([`keys::mods`]) differ (a preset's action), and the edge's
/// is the intended one; the edge on the wire drags the camera exactly as the core given its own bits does.
#[test]
fn vugfacekeynames_raw_host_bits_are_not_the_core_bits() {
    let cases = [
        (MOD_SHIFT, SHIFT, Button::Middle, Action::Pan),
        (MOD_CONTROL, CTRL, Button::Middle, Action::Zoom),
        (MOD_ALT, ALT, Button::Left, Action::Orbit),
    ];
    for (wire, core, button, want) in cases {
        assert_ne!(wire, core, "the values differ");
        assert_eq!(keys::mods(wire), core);
        let raw = Preset::Una.resolve(button, wire);
        let edge = Preset::Una.resolve(button, keys::mods(wire));
        assert_eq!(edge, want, "{button:?} + bit {wire} through the edge");
        assert_ne!(raw, edge, "{button:?} + raw bit {wire} handed to the core must not pass for the edge's");
    }
    assert_eq!((keys::mods(MOD_SUPER), META), (META, META));
    assert_eq!(keys::mods(MOD_SHIFT | MOD_CONTROL | MOD_ALT | MOD_SUPER), SHIFT | CTRL | ALT | META);
    assert_eq!(keys::mods(0x30), 0, "an unknown wire bit is dropped");
    // The wire through the edge: Shift+middle drags as the core's own Shift does, not as the raw bit 1 does.
    let drag = |through_wire: bool, mods: u8| {
        let mut v = opened(&[]);
        let (x, y) = (160.0, 100.0);
        if through_wire {
            v.input(&SMessage::BrowserAuxButton { button: BUTTON_MIDDLE, down: true, x, y, mods, surface: 0 });
            v.input(&SMessage::BrowserMouseMove(x + 30.0, y + 12.0, 0));
            v.input(&SMessage::BrowserAuxButton { button: BUTTON_MIDDLE, down: false, x: x + 30.0, y: y + 12.0, mods, surface: 0 });
        } else {
            v.view.press(&v.model, Button::Middle, mods, x, y);
            v.view.motion(x + 30.0, y + 12.0);
            v.view.release(&v.model, x + 30.0, y + 12.0);
        }
        v.view.camera
    };
    for (wire, core) in [(MOD_SHIFT, SHIFT), (MOD_CONTROL, CTRL)] {
        let edge = drag(true, wire);
        assert_eq!(edge, drag(false, core), "bit {wire} on the wire is the core's {core}");
        assert_ne!(edge, drag(false, wire), "the raw bit {wire} handed to the core is another gesture");
    }
}
