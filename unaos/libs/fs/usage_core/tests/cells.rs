// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//! AMBERTHUMBS (LEDGER SR1484; Peter, R144: "images could show thumbnails or maybe better everything hovered over
//! could have something pop up to give user context"): the pictures in the map and on the card. Which cells show one
//! (pictures and films, large enough, on screen, nearest the pointer first), where (under the label's band, inside the
//! margin the frames are drawn in), what is asked (only what is on screen), a sound's strip without a jump, the words
//! for what is never opened, words only when there is no picture; and the frames for Peter at 960 x 600 and 480 x 320.

mod common;
mod pins;
use common::*;

use std::collections::BTreeSet;

use matrix_core::Kind;
use usage_core::card::{self, Ask, Preview, PreviewKind, Previews, Still};
use usage_core::cells::{BAND, CELL_ASKS, CELL_MIN_H, CELL_MIN_W, INSET, picture_area};
use usage_core::face::{Face, Input, Mods, Target, paint};
use usage_core::held::{Costs, MemHeld};
use usage_core::model::{Budget, Config, build};
use usage_core::treemap::Rect;

const NOW: u64 = 1_790_000_000;
const DAY: u64 = 86_400;
const NONE: Mods = Mods { shift: false, cmd: false };

/// A photos folder: large pictures and a film, small pictures, a song, notes, a picture that does not read, a link,
/// a device, and a folder of more pictures deeper down.
fn photos() -> usage_core::model::Usage {
    let mut m = MemHeld::new(Costs { unit: 4096, per_file_blocks: 0, write_margin: 0 });
    let mut at = 0u64;
    let mut f = |m: &mut MemHeld, p: &str, blocks: u64, age: u64| {
        m.file(p, at, blocks, blocks * 4096, NOW - age * DAY);
        at += blocks;
    };
    f(&mut m, "/Photos/beach.jpg", 900, 400);
    f(&mut m, "/Photos/holiday.mp4", 1400, 1100);
    f(&mut m, "/Photos/mountain.png", 700, 30);
    f(&mut m, "/Photos/city.jpg", 500, 9);
    f(&mut m, "/Photos/song.mp3", 420, 200);
    f(&mut m, "/Photos/notes.txt", 260, 2);
    f(&mut m, "/Photos/broken.jpg", 380, 60);
    for i in 0..6 {
        f(&mut m, &format!("/Photos/icon{i}.png"), 6, 5);
    }
    f(&mut m, "/Photos/shortcut", 2, 3);
    m.facts_mut("/Photos/shortcut").unwrap().kind = Kind::Symlink;
    f(&mut m, "/Photos/printer", 2, 3);
    m.facts_mut("/Photos/printer").unwrap().kind = Kind::Other;
    for i in 0..30 {
        f(&mut m, &format!("/Photos/Old/Deeper/scan{i:02}.jpg"), 8, 900);
    }
    let cfg = Config { now: NOW, old_days: None, old_min_blocks: 0, whole_volume: false };
    build(&mut m, "/Photos", &Budget::default(), cfg).unwrap()
}

fn face(w: i32, h: i32) -> Face {
    let mut f = Face::new(photos(), w, h);
    f.dwell_ms = 500;
    f
}

fn cell_of(f: &Face, path: &str) -> Rect {
    f.cells()
        .iter()
        .filter(|c| matches!(c.item.target, Target::Node(_)) && f.path_of(c.item.target) == Some(path))
        .max_by_key(|c| c.cell.depth)
        .unwrap_or_else(|| panic!("no cell {path}"))
        .cell
        .rect
}

fn rest_on(f: &mut Face, path: &str, t: &mut u64) {
    let (x, y) = cell_of(f, path).centre();
    f.input(Input::Move { x, y });
    *t += 1_000;
    f.input(Input::Tick { ms: *t });
    assert!(f.card.is_some(), "a card for {path}");
}

/// A picture of `kind` fitted inside the ask (4:3 pictures, 16:9 films), a hue of its own a name.
fn picture_for(a: &Ask) -> Still {
    let (aw, ah) = if a.kind == PreviewKind::Film { (16u32, 9u32) } else { (4, 3) };
    let (w, h) = if a.max_w * ah <= a.max_h * aw { (a.max_w, (a.max_w * ah / aw).max(1)) } else { ((a.max_h * aw / ah).max(1), a.max_h) };
    let seed = a.path.bytes().fold(7u32, |s, b| s.wrapping_mul(31).wrapping_add(b as u32));
    let base = [(seed % 200) as u8 + 30, ((seed / 7) % 200) as u8 + 30, ((seed / 49) % 200) as u8 + 30];
    let film = a.kind == PreviewKind::Film;
    let rgba = (0..h)
        .flat_map(|y| (0..w).flat_map(move |x| if film && (y * 8 / h.max(1)) % 2 == 1 { [230, 200, 120, 255] } else { [base[0].saturating_add((x * 60 / w.max(1)) as u8), base[1], base[2].saturating_add((y * 60 / h.max(1)) as u8), 255] }))
        .collect();
    Still { w, h, rgba, of: None }
}

/// The face's worker, stood in for: Pending first for each (path, size), then the answer; every ask recorded.
struct Hook {
    asks: Vec<Ask>,
    passes: u32,
    seen: BTreeSet<(String, u32, u32)>,
    pending_first: bool,
}
impl Hook {
    fn new(pending_first: bool) -> Hook {
        Hook { asks: Vec::new(), passes: 0, seen: BTreeSet::new(), pending_first }
    }
}
impl Previews for Hook {
    fn pass(&mut self) {
        self.passes += 1;
    }
    fn preview(&mut self, a: &Ask) -> Preview {
        self.asks.push(a.clone());
        if self.pending_first && self.seen.insert((a.path.clone(), a.max_w, a.max_h)) {
            return Preview::Pending;
        }
        match a.kind {
            _ if a.path.ends_with("broken.jpg") => Preview::None,
            PreviewKind::Picture => Preview::Still { still: picture_for(a), length_ns: None },
            PreviewKind::Film => Preview::Still { still: picture_for(a), length_ns: Some(5_423_000_000_000) },
            PreviewKind::Sound => Preview::Strip { peaks: (0..40).map(|i| (128.0 + 110.0 * ((i as f32) * 0.55).sin() * ((i as f32) * 0.13).cos()) as u8).collect(), length_ns: 214_000_000_000 },
            PreviewKind::Page => Preview::None,
            PreviewKind::Text => Preview::Lines(vec!["Packing list".into(), "- sun cream".into(), "- the camera's spare battery".into(), "- the tickets (printed)".into()]),
        }
    }
}

// ---- the rule ----

#[test]
fn amberthumbs_cell_rule() {
    // The sizes are the design's, written out (a change to the rule must change this test).
    assert_eq!((CELL_MIN_W, CELL_MIN_H, BAND, INSET), (96, 72, 16, 3));
    assert_eq!(picture_area(Rect::new(0, 0, 95, 400)), None);
    assert_eq!(picture_area(Rect::new(0, 0, 400, 71)), None);
    assert_eq!(picture_area(Rect::new(10, 20, 96, 72)), Some(Rect::new(10 + INSET, 20 + BAND, 96 - 2 * INSET, 72 - BAND - INSET)));
}

#[test]
fn amberthumbs_cells_asked_are_on_screen_pictures_and_films_nearest_first() {
    let mut f = face(960, 600);
    let (x, y) = cell_of(&f, "/Photos/city.jpg").centre();
    f.input(Input::Move { x, y });
    let asks = f.cell_asks();
    let names: Vec<&str> = asks.iter().map(|a| a.path.rsplit('/').next().unwrap()).collect();
    assert_eq!(asks[0].path, "/Photos/city.jpg", "the one under the pointer first: {names:?}");
    for a in &asks {
        assert!(matches!(a.kind, PreviewKind::Picture | PreviewKind::Film), "{a:?}");
        assert!(a.area.w >= CELL_MIN_W - 2 * INSET && a.area.h >= CELL_MIN_H - BAND - INSET);
        assert!(f.cells().iter().any(|c| f.path_of(c.item.target) == Some(a.path.as_str())), "on screen: {}", a.path);
    }
    for never in ["song.mp3", "notes.txt", "shortcut", "printer", "icon0.png"] {
        assert!(!names.contains(&never), "{never} in {names:?}");
    }
    assert!(names.contains(&"holiday.mp4") && names.contains(&"broken.jpg"), "{names:?}");
    assert!(asks.len() <= CELL_ASKS);
    // Nearest first.
    let d = |a: &usage_core::cells::CellAsk| {
        let (cx, cy) = cell_of(&f, &a.path).centre();
        (cx - x) as i64 * (cx - x) as i64 + (cy - y) as i64 * (cy - y) as i64
    };
    assert!(asks.windows(2).all(|w| d(&w[0]) <= d(&w[1])));
}

#[test]
fn amberthumbs_only_what_is_on_screen_is_asked() {
    // Privacy: one poll asks the card's item (none here) and the pictured cells on screen, never the walked tree.
    let mut f = face(960, 600);
    let mut hook = Hook::new(false);
    f.poll(&mut hook);
    let on_screen: BTreeSet<String> = f.cell_asks().into_iter().map(|a| a.path).collect();
    let asked: BTreeSet<String> = hook.asks.iter().map(|a| a.path.clone()).collect();
    assert_eq!(asked, on_screen);
    let walked = f.usage.nodes.iter().filter(|n| n.name.ends_with(".jpg") || n.name.ends_with(".png")).count();
    println!("MEASURE privacy: {} asked of {walked} pictures in the walked tree", asked.len());
    assert!(asked.len() < walked, "the deeper scans are never asked");
    assert!(!asked.iter().any(|p| p.contains("/Deeper/")));
    // Answered once, never asked again.
    let n = hook.asks.len();
    for _ in 0..5 {
        f.poll(&mut hook);
    }
    assert_eq!(hook.asks.len(), n);
    assert_eq!(hook.passes, 6, "each poll opens a pass");
}

#[test]
fn amberthumbs_cell_picture_inside_its_margin_frames_drawn_over() {
    let mut f = face(960, 600);
    let mut hook = Hook::new(false);
    f.poll(&mut hook);
    let r = cell_of(&f, "/Photos/beach.jpg");
    let area = picture_area(r).unwrap();
    let s = f.cell_picture("/Photos/beach.jpg").expect("a picture").clone();
    assert!(s.w as i32 <= area.w && s.h as i32 <= area.h, "asked at the area: never enlarged");
    let plain = paint(&f, None);
    let at = |px: &[u8], x: i32, y: i32| px[((y * 960 + x) * 4) as usize..((y * 960 + x) * 4 + 3) as usize].to_vec();
    let (ox, oy) = (area.x + (area.w - s.w as i32) / 2, area.y + (area.h - s.h as i32) / 2);
    assert_eq!(at(&plain, ox, oy), s.rgba[..3].to_vec(), "the picture's corner where centring puts it");
    // The band keeps the category's colour: the colour key is read there (and in the margin).
    let band = at(&plain, r.x + r.w - 4, r.y + 3);
    let margin = at(&plain, r.x + 1 + INSET / 2, r.y + r.h / 2);
    assert_eq!(band, margin, "band and margin are the category's colour");
    assert_ne!(band, s.rgba[..3].to_vec());
    // Selected and pointed at: every changed pixel is outside the picture.
    let (x, y) = r.centre();
    f.input(Input::Press { x, y, clicks: 1, mods: NONE });
    f.input(Input::Release { x, y });
    let sel = paint(&f, None);
    let mut changed = 0;
    for yy in 0..600 {
        for xx in 0..960 {
            if at(&plain, xx, yy) != at(&sel, xx, yy) {
                changed += 1;
                let inside = xx >= ox && xx < ox + s.w as i32 && yy >= oy && yy < oy + s.h as i32;
                assert!(!inside, "a frame drawn over the picture at {xx},{yy}");
            }
        }
    }
    assert!(changed > 0, "the selection shows");
}

#[test]
fn amberthumbs_cells_follow_the_view() {
    let mut f = face(960, 600);
    let mut hook = Hook::new(false);
    f.poll(&mut hook);
    assert!(f.cell_picture("/Photos/beach.jpg").is_some());
    // Smaller: the areas change, so they are asked again at the new size; gone from view: dropped.
    f.input(Input::Resize { w: 480, h: 320 });
    let before = hook.asks.len();
    f.poll(&mut hook);
    assert!(hook.asks.len() > before, "asked again at the new areas");
    for a in f.cell_asks() {
        let s = f.cell_picture(&a.path);
        assert!(s.is_none_or(|s| s.w as i32 <= a.area.w && s.h as i32 <= a.area.h));
    }
    // Into the deeper folder: the Photos pictures are no longer on screen, so not kept.
    let (x, y) = cell_of(&f, "/Photos/Old").centre();
    f.input(Input::Press { x, y, clicks: 2, mods: NONE });
    f.poll(&mut hook);
    assert!(f.cell_picture("/Photos/beach.jpg").is_none());
}

// ---- the card ----

#[test]
fn amberthumbs_sound_strip_arrives_without_moving_the_card() {
    let mut f = face(960, 600);
    let mut hook = Hook::new(true);
    let mut t = 0;
    rest_on(&mut f, "/Photos/song.mp3", &mut t);
    let c0 = f.card.clone().unwrap();
    assert!(c0.layout.strip.w > 0 && c0.layout.strip.h == card::STRIP_H, "the strip row is reserved at once");
    f.poll(&mut hook);
    assert_eq!(f.card.as_ref().unwrap().answer, Some(Preview::Pending));
    f.poll(&mut hook);
    let c = f.card.clone().unwrap();
    assert!(matches!(c.answer, Some(Preview::Strip { .. })));
    assert_eq!(c.rect, c0.rect, "the strip only fills its row");
    // Its bars are drawn in the row.
    let px = paint(&f, None);
    let s = Rect::new(c.rect.x + c.layout.strip.x, c.rect.y + c.layout.strip.y, c.layout.strip.w, c.layout.strip.h);
    let mid = s.y + s.h / 2;
    let accent: Vec<Vec<u8>> = (s.x..s.x + s.w).map(|x| px[((mid * 960 + x) * 4) as usize..((mid * 960 + x) * 4 + 3) as usize].to_vec()).collect();
    let distinct: BTreeSet<Vec<u8>> = accent.into_iter().collect();
    assert!(distinct.len() >= 2, "bars and the gaps between them");
    // A strip wider than the box is refused.
    let ask = Ask { path: "/x.mp3".into(), kind: PreviewKind::Sound, max_w: 160, max_h: 120, max_bytes: 2048, max_lines: 6 };
    assert_eq!(card::accept(&ask, Preview::Strip { peaks: vec![1; 161], length_ns: 1 }), Preview::None);
    assert_eq!(card::accept(&ask, Preview::Strip { peaks: vec![], length_ns: 1 }), Preview::None);
}

#[test]
fn amberthumbs_what_is_never_opened_says_so() {
    let mut f = face(960, 600);
    let mut hook = Hook::new(false);
    let mut t = 0;
    for (p, words) in [
        ("/Photos/shortcut", "A link to another place; it is shown here, never followed."),
        ("/Photos/printer", "A special file (a device, a pipe or a socket); it is never opened."),
    ] {
        let (x, y) = f.cells().iter().find(|c| f.path_of(c.item.target) == Some(p)).map(|c| c.cell.rect.centre()).unwrap_or((0, 0));
        if (x, y) == (0, 0) {
            // Too small to draw: the list row speaks for it.
            continue;
        }
        f.input(Input::Move { x, y });
        t += 1_000;
        f.input(Input::Tick { ms: t });
        let c = f.card.clone().expect("a card");
        assert!(c.content.facts.iter().any(|l| l == words), "{:?}", c.content.facts);
        assert_eq!(c.content.kind, None, "no preview is asked for it");
    }
    // Asked of the content itself, whatever the map draws.
    let u = photos();
    for (p, words) in [("/Photos/shortcut", "never followed."), ("/Photos/printer", "never opened.")] {
        let i = u.find(p).unwrap();
        let item = usage_core::face::Item { target: Target::Node(i), weight: u.nodes[i].blocks, class: u.nodes[i].class, label: u.nodes[i].name.clone(), mtime: 0 };
        let c = card::content(&u, &item, 1000);
        assert!(c.facts.iter().any(|l| l.ends_with(words)), "{p}: {:?}", c.facts);
        assert_eq!((c.kind, c.path), (None, None));
    }
    let n = hook.asks.len();
    f.poll(&mut hook);
    assert!(hook.asks.iter().skip(n).all(|a| !a.path.ends_with("shortcut") && !a.path.ends_with("printer")));
}

#[test]
fn amberthumbs_no_picture_is_words_only() {
    let mut f = face(960, 600);
    let mut hook = Hook::new(false);
    let mut t = 0;
    rest_on(&mut f, "/Photos/broken.jpg", &mut t);
    let blank = paint(&f, None);
    f.poll(&mut hook);
    let c = f.card.clone().unwrap();
    assert_eq!(c.answer, Some(Preview::None));
    let px = paint(&f, None);
    let b = Rect::new(c.rect.x + c.layout.boxr.x, c.rect.y + c.layout.boxr.y, c.layout.boxr.w, c.layout.boxr.h);
    let at = |px: &[u8], x: i32, y: i32| px[((y * 960 + x) * 4) as usize..((y * 960 + x) * 4 + 3) as usize].to_vec();
    let card_colour = at(&px, c.rect.x + 2, c.rect.y + c.rect.h - 3);
    assert_eq!(at(&px, b.x + b.w / 2, b.y + b.h / 2), card_colour, "the box keeps its room in the card's colour");
    assert_ne!(at(&blank, b.x + b.w / 2, b.y + b.h / 2), card_colour, "while waiting it is the box");
    assert!(f.cell_picture("/Photos/broken.jpg").is_none());
}

// ---- the frames for Peter ----

struct Frames {
    dir: std::path::PathBuf,
    lines: Vec<String>,
    text: FontText,
}
impl Frames {
    fn shot(&mut self, f: &Face, name: &str, did: &str) {
        let file = format!("{name}.png");
        let bytes = png(&paint(f, Some(&mut self.text)), f.w, f.h);
        pins::pin(&format!("thumb/{file}"), &bytes);
        std::fs::write(self.dir.join(&file), bytes).unwrap();
        let says = match &f.card {
            Some(c) => format!("{} \u{2014} {}", c.content.title, c.content.facts.join(" / ")),
            None => f.status(),
        };
        self.lines.push(format!("| {file} | {} x {} | {did} | {says} |", f.w, f.h));
        // The words beside the frame (C9): what the person did and every word the face says, the card's lines whole.
        let mut words = format!("# {file} ({} x {})\n\nWhat the person did: {did}.\n\n", f.w, f.h);
        if let Some(c) = &f.card {
            words.push_str(&format!("The card:\n\n- {}\n", c.content.title));
            for l in &c.content.facts {
                words.push_str(&format!("- {l}\n"));
            }
            match &c.answer {
                Some(Preview::Still { length_ns: Some(n), .. }) | Some(Preview::Strip { length_ns: n, .. }) | Some(Preview::Length(n)) => words.push_str(&format!("- Length {}\n", card::length(*n))),
                Some(Preview::Lines(ls)) => ls.iter().for_each(|l| words.push_str(&format!("- {l}\n"))),
                _ => {}
            }
            words.push_str(&format!("\nIts picture: {}.\n", match &c.answer {
                Some(Preview::Still { .. }) => "shown at the top",
                Some(Preview::Strip { .. }) => "the waveform, under the words",
                Some(Preview::Pending) => "on its way (its room already kept)",
                Some(Preview::None) => "none (words only; the room kept, so the card does not move)",
                _ => "none for this kind",
            }));
        }
        words.push_str(&format!("\nThe status line: {}\n", f.status()));
        let pictured: Vec<String> = f.cell_asks().iter().filter(|a| f.cell_picture(&a.path).is_some()).map(|a| a.path.rsplit('/').next().unwrap().to_string()).collect();
        words.push_str(&format!("\nCells showing a picture: {}.\n", if pictured.is_empty() { String::from("none yet") } else { pictured.join(", ") }));
        std::fs::write(self.dir.join(format!("{name}.words.md")), words).unwrap();
    }
}

#[test]
fn amberthumbs_frames() {
    let dir = std::env::var_os("THUMB_FRAMES").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("thumb-frames"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut fr = Frames { dir, lines: Vec::new(), text: FontText::new() };
    for (w, h) in [(960, 600), (480, 320)] {
        let tag = format!("{w}x{h}");
        let mut t = 0u64;
        // The map loading, then with its pictures: large picture and film cells pictured, small ones and other kinds not.
        let mut f = face(w, h);
        let mut hook = Hook::new(true);
        f.poll(&mut hook);
        fr.shot(&f, &format!("map-loading-{tag}"), "opened the photos folder: the map at once, its pictures on their way");
        f.poll(&mut hook);
        fr.shot(&f, &format!("map-pictures-{tag}"), "the pictures arrived: large picture and film cells show theirs under their names; small ones and other kinds do not");
        // The card on each kind: at once with its words, then its picture.
        for (p, name, did) in [
            ("/Photos/beach.jpg", "card-picture", "rested on a photo: its picture at the top of the card"),
            ("/Photos/holiday.mp4", "card-film", "rested on the holiday film: its first picture and its length"),
            ("/Photos/song.mp3", "card-sound", "rested on a song: its waveform and its length"),
            ("/Photos/notes.txt", "card-text", "rested on notes: its first lines"),
            ("/Photos/broken.jpg", "card-unreadable", "rested on a picture that does not read: its words only, no picture"),
            ("/Photos/Old", "card-folder", "rested on a folder: its words (a folder has no picture)"),
        ] {
            if f.cells().iter().all(|c| f.path_of(c.item.target) != Some(p)) {
                continue;
            }
            let (x, y) = {
                let r = cell_of(&f, p);
                if p.ends_with("Old") { (r.x + 8, r.y + 6) } else { r.centre() }
            };
            f.input(Input::Move { x, y });
            t += 1_000;
            f.input(Input::Tick { ms: t });
            if p.ends_with("beach.jpg") {
                f.poll(&mut hook);
                fr.shot(&f, &format!("card-picture-loading-{tag}"), "rested on a photo: the card at once with its words, its picture on its way");
            }
            f.poll(&mut hook);
            f.poll(&mut hook);
            fr.shot(&f, &format!("{name}-{tag}"), did);
        }
    }
    let table = format!("| frame | size | what the person did | what it says |\n|---|---|---|---|\n{}\n", fr.lines.join("\n"));
    std::fs::write(fr.dir.join("frames-table.md"), table).unwrap();
}

// ---- a first picture is never the last (THUMB-EXIF-SMALL SR1609) ----

/// Answers a flat first picture, then the same twice while the real one is made, then the real one (or none, when
/// the file turns out to show nothing).
struct FirstThenReal {
    asked: std::collections::BTreeMap<(String, u32), u32>,
    real: bool,
}
impl Previews for FirstThenReal {
    fn preview(&mut self, a: &Ask) -> Preview {
        let n = self.asked.entry((a.path.clone(), a.max_w)).or_default();
        *n += 1;
        let grey = |v: u8| Preview::Still { still: Still { w: 8, h: 6, rgba: [v, v, v, 255].repeat(48), of: None }, length_ns: None };
        match (*n, self.real) {
            (1, _) => Preview::Pending,
            (2..=4, _) => grey(9),
            (_, true) => grey(200),
            (_, false) => Preview::None,
        }
    }
    fn more(&self, a: &Ask) -> bool {
        (2..=4).contains(self.asked.get(&(a.path.clone(), a.max_w)).unwrap_or(&0))
    }
}

#[test]
fn thumbexif_the_real_picture_always_replaces_the_first() {
    for real in [true, false] {
        let mut f = face(960, 600);
        let mut t = 0;
        rest_on(&mut f, "/Photos/beach.jpg", &mut t);
        let mut h = FirstThenReal { asked: Default::default(), real };
        let mut changed = Vec::new();
        let mut firsts = 0;
        for _ in 0..8 {
            changed.push(f.poll(&mut h));
            firsts += f.cell_picture("/Photos/beach.jpg").is_some_and(|s| s.rgba[0] == 9) as u32;
        }
        assert_eq!(firsts, 3, "the first picture stood while the real one was made");
        assert_eq!(changed, [true, true, false, false, true, false, false, false], "a repaint for the card's Pending, the first and the real one only");
        let (cell, card) = (f.cell_picture("/Photos/beach.jpg").map(|s| s.rgba[0]), f.card.as_ref().unwrap().answer.clone());
        if real {
            assert_eq!(cell, Some(200));
            assert!(matches!(card, Some(Preview::Still { still, .. }) if still.rgba[0] == 200));
        } else {
            assert_eq!((cell, card), (None, Some(Preview::None)), "a file that shows nothing does not keep its first picture");
        }
        // And it is not asked again.
        let n: u32 = h.asked.values().sum();
        f.poll(&mut h);
        assert_eq!(h.asked.values().sum::<u32>(), n);
    }
}
