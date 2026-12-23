// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MATRIX-VIEW-OPEN (LEDGER SR1833): opening from the file window: each kind goes to one program, by the message that program reads;
//! the line at the foot says what came of it, also when nobody answers; a link leads no further than the window's folder; and
//! nothing on the disk is changed.

use std::path::Path;
use std::time::{Duration, Instant};

use bandy::state::{FsOutcome, FsVerb};
use bandy::{FacetCommand, MatrixEvent, SMessage, TabulaCommand};
use matrix::face::FinderFace;
use usage_core::model::Config;
use usage_core::words;

fn open(d: &Path) -> FinderFace {
    let config = Config { now: 2_000_000_000, old_days: None, old_min_blocks: 0, whole_volume: false };
    FinderFace::open(d.to_path_buf(), config, 700, 500).unwrap()
}
/// Choose `name` and press Enter: what the window says on the bus, and at its foot.
fn enter(f: &mut FinderFace, name: &str) -> (Vec<SMessage>, String) {
    let i = f.window.list().rows().iter().position(|r| r.name == name).unwrap_or_else(|| panic!("no {name}"));
    (0..200).for_each(|_| f.on(&SMessage::BrowserKey("Up".into())));
    (0..i).for_each(|_| f.on(&SMessage::BrowserKey("Down".into())));
    assert_eq!(f.window.list().selected(), Some(i));
    f.on(&SMessage::BrowserKey("Return".into()));
    (f.says(), f.window.note().unwrap_or_default().to_string())
}
/// The one message to a program among `m`, the Finder's own answer beside it.
fn asked(m: &[SMessage]) -> &SMessage {
    let [SMessage::Matrix(MatrixEvent::FsOpResult { verb: FsVerb::Open, outcome: FsOutcome::Ok { .. }, .. }), one] = m else { panic!("{m:?}") };
    one
}

#[test]
fn open_each_kind_asks_the_one_program_that_opens_it() {
    let d = tempfile::tempdir().unwrap();
    let all = [
        ("photo.jpg", "Facet"), ("phone.HEIC", "Facet"), ("film 100%.mp4", "Stria"), ("song.mp3", "Stria"),
        ("notes.txt", "Tabula"), ("data.json", "Tabula"), ("plan.pdf", ""), ("thing.xyzzy", ""), ("README", ""),
    ];
    all.iter().for_each(|n| std::fs::write(d.path().join(n.0), "x").unwrap());
    let mut f = open(d.path());
    let mut receipts = Vec::new();
    for (name, who) in all {
        let (m, note) = enter(&mut f, name);
        let abs = d.path().join(name).to_string_lossy().into_owned();
        if who.is_empty() {
            assert!(matches!(&m[..], [SMessage::Matrix(MatrixEvent::FsOpResult { .. })]), "{name}: {m:?}");
            assert_eq!(note, "Nothing in UnaOS opens this kind of file from here yet.", "{name}");
            continue;
        }
        assert_eq!(note, format!("Asked {who} to open \u{201c}{name}\u{201d}."));
        match (asked(&m), who) {
            (SMessage::Facet(FacetCommand::ImageOpen { path, receipt_id, .. }), "Facet") => {
                assert_eq!(*path, abs);
                receipts.push(*receipt_id);
            }
            (SMessage::Tabula(TabulaCommand::EditorOpen { path, .. }), "Tabula") => assert_eq!(*path, abs),
            (SMessage::PlayMedia { url, title, mime }, "Stria") => {
                assert_eq!((url, title.as_str()), (&format!("file://{abs}"), name));
                assert!(mime == "video/mp4" || mime == "audio/mpeg", "{mime}");
            }
            (m, _) => panic!("{name}: {m:?}"),
        }
    }
    assert!(receipts.len() == 2 && receipts[0] != receipts[1]);
}

#[test]
fn open_says_what_was_answered_and_that_nobody_was_there() {
    let d = tempfile::tempdir().unwrap();
    for n in ["photo.jpg", "film.mp4", "notes.txt"] {
        std::fs::write(d.path().join(n), "x").unwrap();
    }
    let mut f = open(d.path());
    let url = |n: &str| format!("file://{}", d.path().join(n).display());
    let path = |n: &str| d.path().join(n).to_string_lossy().into_owned();
    let info = || bandy::FacetImageInfo {
        path: path("photo.jpg"), format: "jpeg".into(), source_width: 1, source_height: 1, width: 1, height: 1, orientation: 1, colour: "".into(), bit_depth: 8, has_alpha: false, frames: 1, bytes: 1, edits: 0,
    };
    let receipt = |m: &[SMessage]| if let SMessage::Facet(FacetCommand::ImageOpen { receipt_id, .. }) = asked(m) { *receipt_id } else { panic!() };
    // Opened: the line goes. Another's answer is not this window's.
    let r = receipt(&enter(&mut f, "photo.jpg").0);
    f.on(&SMessage::Facet(FacetCommand::ImageOpened { receipt_id: r + 1, handle: 1, info: info() }));
    f.frame();
    assert!(f.window.note().is_some());
    f.on(&SMessage::Facet(FacetCommand::ImageOpened { receipt_id: r, handle: 1, info: info() }));
    f.frame();
    assert_eq!(f.window.note(), None);
    enter(&mut f, "notes.txt");
    f.on(&SMessage::Tabula(TabulaCommand::EditorLoaded { path: path("notes.txt"), content: "x".into(), lines: 1, language: "".into(), read_only: false }));
    f.frame();
    assert_eq!(f.window.note(), None);
    // Refused: in the program's own words.
    let r = receipt(&enter(&mut f, "photo.jpg").0);
    f.on(&SMessage::Facet(FacetCommand::ImageError { receipt_id: r, handle: None, message: "no picture".into() }));
    f.frame();
    assert_eq!(f.window.note(), Some("Facet could not open it: no picture"));
    enter(&mut f, "notes.txt");
    f.on(&SMessage::Tabula(TabulaCommand::EditorError { path: path("notes.txt"), why: "not UTF-8".into() }));
    f.frame();
    assert_eq!(f.window.note(), Some("Tabula could not open it: not UTF-8"));
    enter(&mut f, "film.mp4");
    f.on(&SMessage::MediaError { url: url("film.mp4"), error: "nothing playable".into() });
    f.frame();
    assert_eq!(f.window.note(), Some("Stria could not open it: nothing playable"));
    // Nobody there: said for each, by itself.
    for (n, says) in [
        ("photo.jpg", "Facet opens pictures, but it is not running here."),
        ("film.mp4", "Stria opens films and sounds, but it is not running here."),
        ("notes.txt", "Tabula opens texts, but it is not running here."),
    ] {
        enter(&mut f, n);
        let t = Instant::now();
        while f.window.note() != Some(says) {
            assert!(f.waits() && t.elapsed() < Duration::from_secs(60), "{n}: {:?}", f.window.note());
            f.frame();
            std::thread::sleep(Duration::from_millis(5));
        }
        // An answer that comes after all does no harm, and the next thing done takes the line away.
        f.on(&SMessage::MediaError { url: url("film.mp4"), error: "late".into() });
        f.frame();
        assert_eq!(f.window.note(), Some(says));
        f.on(&SMessage::BrowserKey("Up".into()));
        assert_eq!(f.window.note(), None);
    }
}

#[test]
fn open_a_link_leads_no_further_than_the_folder() {
    let out = tempfile::tempdir().unwrap();
    std::fs::write(out.path().join("secret.txt"), "x").unwrap();
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("Trip/day one")).unwrap();
    std::fs::write(d.path().join("Trip/day one/p.jpg"), "x").unwrap();
    std::fs::write(d.path().join("Trip/list.txt"), "x").unwrap();
    let link = |to: &Path, n: &str| std::os::unix::fs::symlink(to, d.path().join(n)).unwrap();
    link(Path::new("Trip/list.txt"), "to a file");
    link(&d.path().join("Trip/day one"), "to a folder");
    link(Path::new("to a file"), "to a link");
    link(Path::new("nowhere"), "to nothing");
    link(Path::new("to itself"), "to itself");
    link(&out.path().join("secret.txt"), "out.txt");
    link(Path::new("../.."), "up");
    let pipe = d.path().join("pipe");
    assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    link(Path::new("pipe"), "to a pipe");
    let mut f = open(d.path());
    for n in ["to a file", "to a link"] {
        let (m, note) = enter(&mut f, n);
        let SMessage::Tabula(TabulaCommand::EditorOpen { path, .. }) = asked(&m) else { panic!("{m:?}") };
        assert_eq!((path.as_str(), note.as_str()), (d.path().canonicalize().unwrap().join("Trip/list.txt").to_str().unwrap(), "Asked Tabula to open \u{201c}list.txt\u{201d}."));
    }
    for (n, says) in [("to nothing", words::LINK_NOWHERE), ("to itself", words::LINK_NOWHERE), ("out.txt", words::LINK_OUTSIDE), ("up", words::LINK_OUTSIDE), ("pipe", words::NEVER_OPENED)] {
        let (m, note) = enter(&mut f, n);
        assert!(m.is_empty() && note == says, "{n}: {m:?} {note}");
    }
    let (m, note) = enter(&mut f, "to a pipe");
    assert!(m.len() == 1 && note.contains("open targets a file"), "{m:?} {note}");
    // A link to a folder goes there, to the folder itself: out of it is the folder around IT.
    enter(&mut f, "to a folder");
    assert_eq!(f.window.folder(), "Trip/day one");
    f.on(&SMessage::BrowserKey("BackSpace".into()));
    assert_eq!(f.window.folder(), "Trip");
}
