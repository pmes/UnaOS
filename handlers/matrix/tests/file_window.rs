// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! BROWSER-CARD-WINDOW (LEDGER SR1829; Peter, R140): the file window on the bus ([`matrix::face::FinderFace`]) over real
//! files, driven by the messages a Surface sends: to the by-size view and back, from the browser's own walk; and nothing on
//! the disk is changed, whatever is asked.

use std::path::Path;
use std::time::{Duration, Instant};

use bandy::SMessage;
use matrix::face::{FinderFace, SURFACE};
use usage_core::browse::{CELL, Mode, ROW_H};
use usage_core::grid::Cell;
use usage_core::model::Config;
use usage_core::window::BAR_H;

const LONG: Duration = Duration::from_secs(120);

fn open(d: &Path) -> FinderFace {
    FinderFace::open(d.to_path_buf(), Config { now: 2_000_000_000, old_days: None, old_min_blocks: 0, whole_volume: true }, 700, 400).unwrap()
}

/// Frames until `ok`; the last picture that came.
fn until(f: &mut FinderFace, what: &str, ok: impl Fn(&FinderFace) -> bool) -> Option<SMessage> {
    let (t, mut last) = (Instant::now(), None);
    loop {
        if let Some(b) = f.frame() {
            last = Some(b);
        }
        if ok(f) {
            return last;
        }
        assert!(t.elapsed() < LONG, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn key(f: &mut FinderFace, k: &str) {
    f.on(&SMessage::BrowserKey(k.into()));
}

/// Every name, size and time under `d`.
fn tree(d: &Path) -> Vec<String> {
    use std::os::unix::fs::MetadataExt;
    let mut out = Vec::new();
    let mut todo = vec![d.to_path_buf()];
    while let Some(p) = todo.pop() {
        let m = std::fs::symlink_metadata(&p).unwrap();
        out.push(format!("{} {} {} {} {}", p.display(), m.len(), m.mtime_nsec(), m.ctime(), m.ctime_nsec()));
        if m.is_dir() {
            todo.extend(std::fs::read_dir(&p).unwrap().map(|e| e.unwrap().path()));
        }
    }
    out.sort();
    out
}

#[test]
fn filewindow_there_and_back_and_nothing_changed() {
    let d = tempfile::tempdir().unwrap();
    for i in 0..60usize {
        let dir = d.path().join(format!("Trip/day{}", i % 3));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("p{i:02}.dat")), vec![7u8; 4096 * (1 + i)]).unwrap();
    }
    std::fs::write(d.path().join("notes.txt"), "one\ntwo\n").unwrap();
    let before = tree(d.path());
    let mut f = open(d.path());
    let Some(SMessage::SurfaceBlit { url, width: 700, height: 400, pixels, .. }) = f.frame() else { panic!("the first frame") };
    assert_eq!((url.as_str(), pixels.len()), (SURFACE, 700 * 400 * 4));
    // The pointer rests on the folder: its card, in the picture.
    f.on(&SMessage::BrowserMouseMove(80.0, (BAR_H + ROW_H / 2) as f64, 0));
    let with = until(&mut f, "the folder's card", |f| f.window.list().card().is_some_and(|c| c.content.facts.iter().any(|l| l == "63 items")));
    assert!(matches!(with, Some(SMessage::SurfaceBlit { pixels: p, .. }) if p != pixels));
    // Another Surface's pointer is not this one's.
    f.on(&SMessage::BrowserMouseMove(80.0, 390.0, 3));
    assert!(f.window.list().card().is_some());
    // By size, into the folder, and its largest file back in the list.
    key(&mut f, "u");
    until(&mut f, "by size", |f| f.window.by_size().is_some());
    for k in ["Down", "Return", "Down", "Return", "Down"] {
        key(&mut f, k);
    }
    let path = f.window.by_size().unwrap().selected.iter().next().unwrap().clone();
    assert!(path.starts_with("Trip/day") && path.ends_with(".dat"), "{path}");
    // Delete is asked and refused in words.
    key(&mut f, "Delete");
    let note = f.window.note().unwrap().to_string();
    assert!(note.starts_with("Nothing was removed"), "{note}");
    println!("the window says: {note}");
    key(&mut f, "r");
    let at = |f: &FinderFace| f.window.list().selected().map(|i| f.window.list().rows()[i].path.clone());
    assert_eq!((f.window.by_size().is_some(), at(&f)), (false, Some(path.clone())));
    key(&mut f, "u");
    assert_eq!(f.window.by_size().map(|s| s.selected.iter().next().cloned()), Some(Some(path)), "back where it was");
    // Every other key, a wheel and presses all over, in both views.
    for _ in 0..2 {
        for k in ["g", "Right", "Left", "Down", "g", "Delete", "Shift+Delete", "c", "space", "Delete", "c", "v", "m", "h", "i", "x", "Escape", "BackSpace", "Down", "Return", "Ctrl+x", "Delete"] {
            key(&mut f, k);
            f.frame();
        }
        for (x, y) in [(5.0, 5.0), (100.0, 40.0), (650.0, 40.0), (650.0, 60.0), (300.0, 300.0)] {
            f.on(&SMessage::BrowserButton { down: true, x, y, mods: 0, surface: 0 });
            f.on(&SMessage::BrowserButton { down: false, x, y, mods: 0, surface: 0 });
            f.on(&SMessage::BrowserScroll(0.0, 40.0, 0));
            f.frame();
        }
        key(&mut f, "u");
        until(&mut f, "quiet", |f| f.window.by_size().is_some() || f.window.note().is_none());
    }
    assert_eq!(tree(d.path()), before, "nothing was removed, moved, renamed or written");
    // With nothing going on it wants no more frames.
    until(&mut f, "it comes to rest", |f| !f.waits());
    f.on(&SMessage::SurfaceResend { url: SURFACE.into() });
    assert!(f.waits() && matches!(f.frame(), Some(SMessage::SurfaceBlit { .. })), "a surface that lost it gets it whole");
}

/// FIRST-NEVER-LAST (LEDGER SR1925): left alone in any view, with a card open or not, the window comes to rest, and then wants no frame at all while its
/// folder is looked at again and again.
#[test]
fn filewindow_left_alone_draws_nothing() {
    let d = tempfile::tempdir().unwrap();
    for i in 0..30u8 {
        std::fs::write(d.path().join(format!("p{i:02}.png")), gneiss_pal::dsp::image::encode_rgba(64, 48, &[i, i, i, 255].repeat(64 * 48)).unwrap()).unwrap();
    }
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../unaos/libs/media/demux_core/tests/data/wpt/vp9.mp4"), d.path().join("a film.mp4")).unwrap();
    std::thread::sleep(Duration::from_millis(50)); // a folder written to this very moment is listed once more
    let mut f = open(d.path());
    f.trash_in(Box::new(matrix::bin::HostTrash::new(d.path().to_path_buf(), Some(d.path().to_path_buf()))));
    for (what, keys) in [("the list", "Down"), ("the pictures", "g"), ("by size", "u Home i"), ("the Trash", "u Home Delete t Home")] {
        for k in keys.split(' ') {
            key(&mut f, k);
            f.frame();
            if k == "u" {
                until(&mut f, "by size, or back", |f| !f.waits());
            }
        }
        // Its card comes by resting, and what the card says; then there is nothing left to wait for.
        let t = Instant::now();
        let mut still = 0;
        while still < 100 {
            still = if f.waits() { f.frame(); 0 } else { still + 1 };
            assert!(t.elapsed() < Duration::from_secs(60), "{what} never comes to rest");
            std::thread::sleep(Duration::from_millis(5));
        }
        let (looks, t, mut frames) = (f.looks(), Instant::now(), 0);
        while f.looks() < looks + 70 && t.elapsed() < Duration::from_secs(8) {
            if f.waits() {
                frames += 1;
                f.frame();
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(frames, 0, "{what}: frames for nothing");
    }
}

/// One walk for the list's cards and the by-size view: run alone under `strace -c`, the looks at the disk with `BY_SIZE` set
/// are those without it.
#[test]
#[ignore = "opens WALK_TREE, waits for its card's sizes and, with BY_SIZE set, shows it by size"]
fn filewindow_walk_probe() {
    let mut f = open(Path::new(&std::env::var("WALK_TREE").expect("WALK_TREE: a folder")));
    f.on(&SMessage::BrowserMouseMove(80.0, (BAR_H + ROW_H / 2) as f64, 0));
    until(&mut f, "its card", |f| f.window.list().card().is_some_and(|c| c.content.facts.last().unwrap().starts_with("Frees")));
    if std::env::var_os("BY_SIZE").is_some() {
        key(&mut f, "u");
        until(&mut f, "by size", |f| f.window.by_size().is_some());
    }
}

/// BROWSER-GRID (LEDGER SR1831): pictures through the window, at the places kept for them, and a new pass of the wheel.
#[test]
fn filewindow_a_folder_as_pictures() {
    let d = tempfile::tempdir().unwrap();
    for i in 0..60u32 {
        let (w, h) = [(300, 200), (200, 300), (260, 260)][i as usize % 3];
        std::fs::write(d.path().join(format!("p{i:02}.png")), gneiss_pal::dsp::image::encode_rgba(w, h, &[(i * 4) as u8, 90, 160, 255].repeat((w * h) as usize)).unwrap()).unwrap();
    }
    std::fs::write(d.path().join("cut.png"), b"\x89PNG\r\n\x1a\n and nothing").unwrap();
    let mut f = open(d.path());
    f.on(&SMessage::BrowserKey("g".into()));
    assert_eq!(f.window.list().mode(), Mode::Grid);
    let seen = |f: &FinderFace| usage_core::browse::visible(Mode::Grid, f.window.list().view(), 61);
    let full = |f: &FinderFace| f.window.list().view().w == 700 && seen(f).all(|i| !matches!(f.window.list().cell(i), Cell::Coming(..)));
    until(&mut f, "the first screen", full);
    let p = f.window.list();
    assert!(matches!(p.cell(0), Cell::Glyph(..)), "cut.png shows no picture and is not waited for");
    let Cell::Picture(s, at) = p.cell(1) else { panic!() };
    assert_eq!(((s.w, s.h), (at.w, at.h)), ((96, 63), (96, 63)));
    assert_eq!(s.rgba[..4], [0, 90, 160, 255]);
    f.on(&SMessage::BrowserScroll(0.0, 3.0 * CELL as f64, 0));
    assert_eq!(f.window.list().view().scroll, 3 * CELL);
    until(&mut f, "the next", full);
    // A notch of a wheel is a row of pictures; a touchpad's pixels are pixels.
    for (dy, to) in [(-3.0, 2 * CELL), (-20.4, 2 * CELL - 20), (3.0, 3 * CELL - 20)] {
        f.on(&SMessage::BrowserScroll(0.0, dy, 0));
        assert_eq!(f.window.list().view().scroll, to);
    }
}

/// WHEEL-NOTCH (LEDGER SR1837): a wheel's notch is a row, the scroll that is sent with it is not a second one, and once the Surface has said its
/// state a scroll without a notch is in pixels, three whole ones too.
#[test]
fn wheelnotch_a_notch_is_a_row_and_three_pixels_are_three() {
    let d = tempfile::tempdir().unwrap();
    (0..90).for_each(|i| std::fs::write(d.path().join(format!("n{i:02}.dat")), "x").unwrap());
    let mut f = open(d.path());
    f.on(&SMessage::BrowserKey("g".into()));
    f.frame();
    let mut at = 0;
    let mut moves = |f: &mut FinderFace, m: &[SMessage], by: i32, what: &str| {
        m.iter().for_each(|m| f.on(m));
        at += by;
        assert_eq!(f.window.list().view().scroll, at, "{what}");
    };
    let scroll = |dy| SMessage::BrowserScroll(0.0, dy, 0);
    let notch = |dy: f64| [SMessage::SurfaceNotch { dx: 0.0, dy, surface: 0 }, scroll(3.0 * dy)];
    moves(&mut f, &[scroll(3.0)], CELL, "a Surface that says no states: a guess");
    f.on(&SMessage::SurfaceState { url: "other".into(), shown: true, focused: true, pointer: true });
    moves(&mut f, &[scroll(3.0)], CELL, "that was another's");
    f.on(&SMessage::SurfaceState { url: SURFACE.into(), shown: true, focused: true, pointer: true });
    moves(&mut f, &[scroll(3.0)], 3, "pixels");
    moves(&mut f, &[scroll(-3.0)], -3, "pixels");
    moves(&mut f, &notch(1.0), CELL, "a notch");
    moves(&mut f, &[scroll(3.0)], 3, "the scroll after its own is pixels again");
    moves(&mut f, &notch(-2.0), -2 * CELL, "two at once, back");
    // A fine wheel: two and a half add up, and ten tenths are one.
    for (by, rows) in [(0.5, 0), (0.5, 1), (0.5, 0), (1.0, 1), (-0.5, 0)] {
        moves(&mut f, &notch(by), rows * CELL, "halves");
    }
    (0..9).for_each(|_| moves(&mut f, &notch(0.1), 0, "tenths"));
    moves(&mut f, &notch(0.1), CELL, "tenths");
    // Sideways, and another Surface's.
    moves(&mut f, &[SMessage::SurfaceNotch { dx: 1.0, dy: 0.0, surface: 0 }, SMessage::BrowserScroll(3.0, 0.0, 0)], 0, "sideways");
    moves(&mut f, &[SMessage::SurfaceNotch { dx: 0.0, dy: 1.0, surface: 1 }, SMessage::BrowserScroll(0.0, 3.0, 1)], 0, "another's");
    moves(&mut f, &[scroll(5.0)], 5, "which leaves nothing behind");
}
