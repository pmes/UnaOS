// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AMBERHOVER (SR1366; Peter, R144: "everything hovered over could have something pop up to give user context"):
//! the hover card on the UnaFS fixture and on core-only volumes. When it shows (the face's clock), what it says per
//! kind (pinned), where it opens (never outside the view, off the cell it describes when there is room), the
//! preview hook (Pending then a still, one answer kept, nothing pre-fetched, the card's size fixed before the
//! answer, a smaller still centred, a larger one refused), the key, the list row, and what the outdated list offers.

mod common;
mod pins;
use common::*;

use std::collections::VecDeque;

use usage_core::card::{self, Ask, Preview, PreviewKind, Previews, Still};
use usage_core::face::{Face, Input, Key, Level, Mods, Target, Text, paint};
use usage_core::held::{Costs, MemHeld, SnapReach, Totals, Version};
use usage_core::model::{Budget, Config, build};
use usage_core::treemap::{Rect, Show};
use usage_core::{Returns, candidates, offered};

const W: i32 = 960;
const H: i32 = 600;
const NONE: Mods = Mods { shift: false, cmd: false };

fn centre_of(f: &Face, path: &str) -> (i32, i32) {
    f.cells()
        .iter()
        .filter(|c| matches!(c.item.target, Target::Node(_)) && f.path_of(c.item.target) == Some(path))
        .max_by_key(|c| c.cell.depth)
        .unwrap_or_else(|| panic!("no cell {path}"))
        .cell
        .rect
        .centre()
}

fn open(f: &mut Face, path: &str) {
    let (x, y) = centre_of(f, path);
    f.input(Input::Press { x, y, clicks: 2, mods: NONE });
}

/// The fixture face inside `path` (a folder).
fn face_in(path: &[&str]) -> Face {
    let mut fs = volume();
    let mut f = Face::new(usage_of(&mut fs), W, H);
    for p in path {
        open(&mut f, p);
    }
    f
}

/// Where to point at `path`: a file's centre; a folder's label band (its centre lies on what is inside it).
fn point_at(f: &Face, path: &str) -> (i32, i32) {
    let c = f
        .cells()
        .iter()
        .filter(|c| matches!(c.item.target, Target::Node(_)) && f.path_of(c.item.target) == Some(path))
        .max_by_key(|c| c.cell.depth)
        .unwrap_or_else(|| panic!("no cell {path}"));
    let r = c.cell.rect;
    let folder = f.usage.find(path).is_some_and(|i| f.usage.nodes[i].kind == usage_core::NodeKind::Dir);
    if folder { (r.x + 8, r.y + 6) } else { r.centre() }
}

/// Rest the pointer on `path`'s cell until the card shows.
fn rest_on(f: &mut Face, path: &str, t: &mut u64) {
    let (x, y) = point_at(f, path);
    f.input(Input::Move { x, y });
    *t += 1_000;
    f.input(Input::Tick { ms: *t });
    assert!(f.card.is_some(), "a card for {path}");
}

/// A hook that answers from a script and records every ask.
struct Rec {
    asks: Vec<Ask>,
    script: VecDeque<Preview>,
    /// AMBERTHUMBS (SR1484): the pictured cells' asks (each at its cell's own area), answered with no picture here.
    cells: Vec<Ask>,
}

/// The card's ask is at the card's box (a picture's, a film's) or for a sound or a text; a cell's is at its own area.
fn card_ask(a: &Ask) -> bool {
    (a.max_w, a.max_h) == (card::BOX_W, card::BOX_H) || matches!(a.kind, PreviewKind::Sound | PreviewKind::Text)
}

impl Previews for Rec {
    fn preview(&mut self, a: &Ask) -> Preview {
        if !card_ask(a) {
            self.cells.push(a.clone());
            return Preview::None;
        }
        self.asks.push(a.clone());
        self.script.pop_front().unwrap_or(Preview::None)
    }
}

fn still(w: u32, h: u32, rgb: [u8; 3]) -> Still {
    Still { w, h, rgba: (0..w * h).flat_map(|_| [rgb[0], rgb[1], rgb[2], 255]).collect(), of: None }
}

#[test]
fn c1_the_words_per_kind() {
    let mut t = 0u64;
    // A film: the preview box at the top, the facts under it, its length reserved.
    let mut f = face_in(&["/home", "/home/una", "/home/una/Media"]);
    rest_on(&mut f, "/home/una/Media/holiday-2019.mp4", &mut t);
    let c = f.card.clone().unwrap();
    assert_eq!(c.content.title, "holiday-2019.mp4");
    assert_eq!(
        c.content.facts,
        ["Film (MP4)", "In /home/una/Media", "250 KB \u{b7} 77% of this view \u{b7} 3% of the disk", "Changed 3 years ago", "Frees 250 KB once the Trash is emptied."]
    );
    assert_eq!(c.content.kind, Some(PreviewKind::Film));
    assert!(c.content.box_top() && c.layout.boxr.w == 160 && c.layout.boxr.h == 120 && c.layout.reserved == 1);
    // A text file with kept versions: facts first, its first lines reserved under them.
    let mut f = face_in(&["/home", "/home/una", "/home/una/Documents"]);
    rest_on(&mut f, "/home/una/Documents/notes.txt", &mut t);
    let c = f.card.clone().unwrap();
    assert_eq!(c.content.facts, PINNED_NOTES);
    assert_eq!(c.content.kind, Some(PreviewKind::Text));
    assert!(!c.content.box_top() && c.layout.boxr.w == 0 && c.layout.reserved == 6);
    // A folder: items, largest, when it changed.
    let mut f = face_in(&["/home", "/home/una"]);
    rest_on(&mut f, "/home/una/Documents", &mut t);
    assert_eq!(f.card.clone().unwrap().content.facts, PINNED_FOLDER);
    // Something in the Trash.
    let mut f = face_in(&["/home", "/home/una", "/home/una/.Trash"]);
    rest_on(&mut f, "/home/una/.Trash/old-scan.png", &mut t);
    assert_eq!(f.card.clone().unwrap().content.facts, PINNED_TRASHED);
    // Every hidden part, at the disk's level with the parts as their own cells: what it IS, in plain words.
    let mut fs = volume();
    let mut f = Face::new(usage_of(&mut fs), W, H);
    f.input(Input::Key(Key::Char('h'), NONE));
    assert_eq!(f.show, Show::Separate);
    let mut seen = Vec::new();
    for c in f.cells().to_vec() {
        if let Target::Part(_) = c.item.target {
            let (x, y) = c.cell.rect.centre();
            f.input(Input::Move { x, y });
            t += 1_000;
            f.input(Input::Tick { ms: t });
            let k = f.card.clone().unwrap();
            seen.push(format!("{}: {}", k.content.title, k.content.facts.join(" ")));
            f.input(Input::Move { x: 1, y: 5 });
        }
    }
    seen.sort();
    assert_eq!(seen, PINNED_PARTS);
    for s in &seen {
        let low = s.to_lowercase();
        for bad in ["pinned", "generation", "reserve", "block", "inode", "overhead"] {
            assert!(!low.contains(bad), "{bad:?} in {s:?}");
        }
    }
}

const PINNED_NOTES: [&str; 6] = [
    "Text (TXT)",
    "In /home/una/Documents",
    "29 KB \u{b7} 44% of this view \u{b7} under 1% of the disk",
    "Changed today",
    "+2 kept versions holding 8 KB",
    "Frees 29 KB once the Trash is emptied.",
];
const PINNED_FOLDER: [&str; 7] = [
    "Folder",
    "In /home/una",
    "74 KB \u{b7} 1% of this view \u{b7} 1% of the disk",
    "3 items",
    "Largest: notes.txt 29 KB (39%), draft.odt 21 KB (28%), report.pdf 16 KB (22%)",
    "Changed between 40 days ago and today",
    "Frees 74 KB once the Trash is emptied.",
];
const PINNED_TRASHED: [&str; 6] = [
    "Picture (PNG)",
    "In /home/una/.Trash",
    "25 KB \u{b7} 43% of this view \u{b7} under 1% of the disk",
    "Changed 3 months ago",
    "Moved to the Trash 10 days ago",
    "Removing it frees 25 KB. This cannot be undone.",
];
const PINNED_PARTS: [&str; 5] = [
    "Free: Room for new files: 2 MB.",
    "Held back for safety: Room your computer keeps so it can always delete things, even when the disk is full: 262 KB. Your files cannot use it.",
    "Kept versions: Earlier contents of your files, kept when a file was saved over. They hold 16 KB. You can remove them, oldest first, from the list of things you could remove; once removed they cannot be brought back.",
    "The file system's own share: The disk's own records of where every file is: 78 KB. They cannot be removed; they shrink when files are removed.",
    "Trash: Things you moved to the Trash. They can be put back until the Trash is emptied. Emptying it frees 57 KB and cannot be undone.",
];

#[test]
fn c2_the_card_waits_for_the_pointer_to_rest() {
    let mut f = face_in(&["/home", "/home/una", "/home/una/Media"]);
    let (x, y) = centre_of(&f, "/home/una/Media/photo.jpg");
    f.input(Input::Tick { ms: 10_000 });
    f.input(Input::Move { x, y });
    f.input(Input::Tick { ms: 10_499 });
    assert!(f.card.is_none(), "not before the dwell");
    f.input(Input::Tick { ms: 10_500 });
    assert!(f.card.is_some(), "at the dwell");
    // Another thing: hidden, and the rest starts again.
    let (x2, y2) = centre_of(&f, "/home/una/Media/song.mp3");
    f.input(Input::Move { x: x2, y: y2 });
    assert!(f.card.is_none());
    f.input(Input::Tick { ms: 10_900 });
    assert!(f.card.is_none());
    f.input(Input::Tick { ms: 11_000 });
    assert_eq!(f.card.as_ref().map(|c| c.item.label.as_str()), Some("song.mp3"));
    // Off the map: gone. A press: gone.
    f.input(Input::Move { x: 5, y: 5 });
    assert!(f.card.is_none());
    f.input(Input::Move { x: x2, y: y2 });
    f.input(Input::Tick { ms: 12_000 });
    assert!(f.card.is_some());
    f.input(Input::Press { x: x2, y: y2, clicks: 1, mods: NONE });
    assert!(f.card.is_none());
}

#[test]
fn c3_the_preview_arrives_without_moving_the_card() {
    let mut f = face_in(&["/home", "/home/una", "/home/una/Media"]);
    let mut rec = Rec { asks: Vec::new(), cells: Vec::new(), script: VecDeque::from([Preview::Pending, Preview::Still { still: still(100, 60, [200, 40, 40]), length_ns: None }]) };
    // Nothing is asked for a card before a card shows (the pictured cells on screen are: SR1484, cells.rs).
    f.poll(&mut rec);
    assert!(rec.asks.is_empty());
    assert!(!rec.cells.is_empty(), "the map's pictured cells are asked for");
    assert!(!f.poll(&mut rec), "a cell answered once is not asked again");
    let mut t = 0;
    rest_on(&mut f, "/home/una/Media/photo.jpg", &mut t);
    assert!(rec.asks.is_empty(), "nothing before the face's frame pass");
    let r0 = f.card.as_ref().unwrap().rect;
    let px0 = paint(&f, None);
    // Pending: the facts are there, the box drawn empty at its size.
    f.poll(&mut rec);
    let c = f.card.clone().unwrap();
    assert_eq!(c.answer, Some(Preview::Pending));
    assert_eq!(c.rect, r0, "the card does not move while it waits");
    assert_eq!(paint(&f, None), px0, "a waiting preview draws the same as no answer yet");
    // The still: kept, centred, never stretched; the card's rectangle unchanged.
    f.poll(&mut rec);
    let c = f.card.clone().unwrap();
    assert!(matches!(c.answer, Some(Preview::Still { .. })));
    assert_eq!(c.rect, r0, "the answer only fills the box");
    let px = paint(&f, None);
    let b = Rect::new(c.rect.x + c.layout.boxr.x, c.rect.y + c.layout.boxr.y, c.layout.boxr.w, c.layout.boxr.h);
    let at = |x: i32, y: i32| px[((y * W + x) * 4) as usize..((y * W + x) * 4 + 3) as usize].to_vec();
    assert_eq!(at(b.x + b.w / 2, b.y + b.h / 2), [200, 40, 40], "the still sits in the middle of the box");
    assert_eq!(at(b.x + (b.w - 100) / 2, b.y + (b.h - 60) / 2), [200, 40, 40], "its corner where centring puts it");
    assert_ne!(at(b.x + 2, b.y + 2), [200, 40, 40], "the box around a smaller still stays the box");
    // Kept: never asked again, however often the face polls.
    for _ in 0..10 {
        assert!(!f.poll(&mut rec));
    }
    assert_eq!(rec.asks.len(), 2);
    for a in &rec.asks {
        assert_eq!((a.path.as_str(), a.kind, a.max_w, a.max_h, a.max_bytes, a.max_lines), ("/home/una/Media/photo.jpg", PreviewKind::Picture, 160, 120, 2048, 6));
    }
    // STEADY: 50 one-pixel moves inside the same cell: one rectangle, no ask.
    let (x, y) = centre_of(&f, "/home/una/Media/photo.jpg");
    for k in 0..50 {
        f.input(Input::Move { x: x + (k % 7) - 3, y: y + (k % 5) - 2 });
        f.poll(&mut rec);
        assert_eq!(f.card.as_ref().map(|c| c.rect), Some(r0));
    }
    assert_eq!(rec.asks.len(), 2, "no extra ask while the pointer stays");
    // Away: the answer is dropped (the core holds no preview with no card).
    f.input(Input::Move { x: 5, y: 5 });
    assert!(f.card.is_none());
    // A still larger than asked, or with the wrong byte count, is refused.
    let ask = rec.asks[0].clone();
    assert_eq!(card::accept(&ask, Preview::Still { still: still(161, 50, [1, 2, 3]), length_ns: None }), Preview::None);
    let mut bad = still(10, 10, [1, 2, 3]);
    bad.rgba.pop();
    assert_eq!(card::accept(&ask, Preview::Still { still: bad, length_ns: None }), Preview::None);
    assert_eq!(card::accept(&ask, Preview::Lines((0..9).map(|i| format!("{i}")).collect())), Preview::Lines((0..6).map(|i| format!("{i}")).collect()));
    // A card with no preview kind (a folder) never asks.
    let n = rec.asks.len();
    let mut f = face_in(&["/home", "/home/una"]);
    rest_on(&mut f, "/home/una/Documents", &mut t);
    f.poll(&mut rec);
    assert_eq!(rec.asks.len(), n);
}

#[test]
fn c4_the_card_stays_in_the_view() {
    let mut f = face_in(&["/home", "/home/una"]);
    let mut t = 0u64;
    let mut shown = 0;
    for y in (24..H - 22).step_by(20) {
        for x in (2..W).step_by(20) {
            f.input(Input::Move { x: 1, y: 5 });
            f.input(Input::Move { x, y });
            t += 1_000;
            f.input(Input::Tick { ms: t });
            let Some(c) = &f.card else { continue };
            shown += 1;
            let r = c.rect;
            assert!(r.x >= 0 && r.y >= 0 && r.x + r.w <= W && r.y + r.h <= H, "{r:?} at ({x},{y})");
            if c.cell.w < W / 3 && c.cell.h < H / 3 {
                assert!(!r.intersects(&c.cell), "{r:?} covers {:?} at ({x},{y})", c.cell);
            }
        }
    }
    assert!(shown > 500, "{shown}");
    // A view smaller than the card: clamped into it, never outside.
    let mut f = face_in(&["/home", "/home/una"]);
    f.input(Input::Resize { w: 260, h: 150 });
    for (x, y) in [(2, 30), (250, 30), (2, 140), (250, 140)] {
        f.input(Input::Move { x: 1, y: 5 });
        f.input(Input::Move { x, y });
        t += 1_000;
        f.input(Input::Tick { ms: t });
        if let Some(c) = &f.card {
            let r = c.rect;
            assert!(r.x >= 0 && r.y >= 0 && r.x + r.w <= 260 && (r.y + r.h <= 150 || r.y == 0), "{r:?}");
        }
    }
}

#[test]
fn c5_the_key_shows_the_card_of_the_selection() {
    let mut f = face_in(&["/home", "/home/una", "/home/una/Media"]);
    f.input(Input::Key(Key::Char('i'), NONE));
    assert!(f.card.is_none(), "nothing selected: no card");
    let (x, y) = centre_of(&f, "/home/una/Media/song.mp3");
    f.input(Input::Press { x, y, clicks: 1, mods: NONE });
    f.input(Input::Key(Key::Char('i'), NONE));
    let c = f.card.clone().unwrap();
    assert!(c.by_key);
    assert_eq!(c.item.label, "song.mp3");
    assert_eq!(c.content.kind, Some(PreviewKind::Sound));
    f.input(Input::Key(Key::Char('i'), NONE));
    assert!(f.card.is_none());
    f.input(Input::Key(Key::Char('i'), NONE));
    f.input(Input::Key(Key::Esc, NONE));
    assert!(f.card.is_none());
    assert_eq!(f.level(), Level::Node(f.usage.find("/home/una/Media").unwrap()), "Esc closed the card, not the folder");
}

#[test]
fn c6_a_list_row_has_the_same_card() {
    let mut f = face_in(&["/home", "/home/una"]);
    let pr = f.pane_rect();
    let i = f.rows().iter().position(|r| r.label == "Documents").unwrap();
    f.input(Input::Move { x: pr.x + 40, y: pr.y + i as i32 * 18 + 9 });
    f.input(Input::Tick { ms: 5_000 });
    let c = f.card.clone().unwrap();
    assert_eq!(c.item.label, "Documents");
    assert_eq!(c.content.facts, PINNED_FOLDER, "the same card as the map's cell");
    assert!(c.rect.x + c.rect.w <= pr.x, "it opens over the map, beside the list: {:?}", c.rect);
}

#[test]
fn c7_the_list_offers_only_what_frees_something() {
    let mut fs = volume();
    let u = usage_of(&mut fs);
    let all = candidates(&u);
    let off = offered(&u);
    let zero: Vec<_> = all.iter().filter(|c| c.returns == Returns::Exact(0)).collect();
    assert_eq!(zero.len(), 1, "notes.txt's newer version frees nothing by itself");
    assert!(off.iter().all(|c| c.returns.shown() > 0));
    assert_eq!(off.len(), all.len() - 1);
    // Still visible under its file.
    let n = u.find("/home/una/Documents/notes.txt").unwrap();
    assert_eq!(u.nodes[n].versions.len(), 2);
    // A snapshot that keeps a version: not offered; a snapshot holding nothing of its own: not offered.
    let mut m = MemHeld::new(Costs { unit: 1_000_000, per_file_blocks: 0, write_margin: 0 });
    m.totals = Some(Totals { block_count: 1_000, free: 100, reserve: 10 });
    m.file("/a/doc.txt", 0, 10, 10, NOW);
    m.facts_mut("/a/doc.txt").unwrap().versions = vec![Version { seq: 1, mtime: NOW - DAY, size: 5, kept: 5, runs: vec![(100, 5)] }];
    m.snaps = vec![SnapReach { generation: 7, name: "s".into(), timestamp: NOW, runs: vec![(0, 10), (100, 5)] }];
    let cfg = Config { now: NOW, old_days: None, old_min_blocks: 0, whole_volume: true };
    let u = build(&mut m, "/", &Budget::default(), cfg).unwrap();
    let all = candidates(&u);
    assert!(all.iter().any(|c| matches!(c.returns, Returns::Pinned { .. })));
    assert!(all.iter().any(|c| c.returns == Returns::AtLeast(0)));
    assert!(offered(&u).is_empty(), "{:?}", offered(&u));
}

// ---- the frames for Peter: the card on each kind, while waiting and after, and at the edges ----

/// A test preview hook: a synthetic picture (a gradient), a film's poster (bands) and length, a sound's length, a
/// text's first lines. It answers Pending once per item first, the way a real road answers while it works.
struct Synth {
    seen: std::collections::BTreeSet<String>,
}

impl Previews for Synth {
    fn preview(&mut self, a: &Ask) -> Preview {
        // These frames are the card's (AMBERHOVER's): a pictured cell's ask (SR1484) has no picture here.
        if !card_ask(a) {
            return Preview::None;
        }
        if self.seen.insert(a.path.clone()) {
            return Preview::Pending;
        }
        match a.kind {
            PreviewKind::Picture => {
                let (w, h) = (a.max_w, a.max_w * 2 / 3);
                let rgba = (0..h).flat_map(|y| (0..w).flat_map(move |x| [(60 + x) as u8, (90 + y) as u8, 180, 255])).collect();
                Preview::Still { still: Still { w, h, rgba, of: None }, length_ns: None }
            }
            PreviewKind::Film => {
                let (w, h) = (a.max_w, a.max_w * 9 / 16);
                let rgba = (0..h).flat_map(|y| (0..w).flat_map(move |x| if (y / 15) % 2 == 0 { [30, 70 + (x / 2) as u8, 120, 255] } else { [220, 180, 90, 255] })).collect();
                Preview::Still { still: Still { w, h, rgba, of: None }, length_ns: Some(2_537_000_000_000) }
            }
            PreviewKind::Sound => Preview::Length(203_000_000_000),
            PreviewKind::Page => Preview::None,
            PreviewKind::Text => Preview::Lines(vec![
                "Notes for Thursday".into(),
                "- call the plumber about the kitchen tap".into(),
                "- book the train for the 14th".into(),
                "- the photos from the holiday are in Media".into(),
            ]),
        }
    }
}

#[test]
fn hover_frames() {
    let dir = std::env::var_os("USAGE_FRAMES").map(std::path::PathBuf::from).unwrap_or_else(|| std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("usage-frames"));
    std::fs::create_dir_all(&dir).unwrap();
    let mut text = FontText::new();
    let mut lines = Vec::new();
    let mut shot = |f: &Face, name: &str, did: &str, text: &mut FontText| {
        let file = format!("card-{name}.png");
        let bytes = png(&paint(f, Some(text)), f.w, f.h);
        pins::pin(&format!("usage/{file}"), &bytes);
        std::fs::write(dir.join(&file), bytes).unwrap();
        let c = f.card.as_ref().unwrap();
        lines.push(format!("| {file} | {did} | {} \u{2014} {} |", c.content.title, c.content.facts.join(" / ")));
    };
    let mut t = 0u64;
    let mut syn = Synth { seen: Default::default() };
    // A picture: waiting, then with its thumbnail.
    let mut f = face_in(&["/home", "/home/una", "/home/una/Media"]);
    rest_on(&mut f, "/home/una/Media/photo.jpg", &mut t);
    f.poll(&mut syn);
    shot(&f, "picture-pending", "rested on a photo: the card at once, its picture still on its way", &mut text);
    let r = f.card.as_ref().unwrap().rect;
    f.poll(&mut syn);
    assert_eq!(f.card.as_ref().unwrap().rect, r);
    shot(&f, "picture", "the picture arrived: the same card, the box filled", &mut text);
    // A film: poster and length.
    rest_on(&mut f, "/home/una/Media/holiday-2019.mp4", &mut t);
    f.poll(&mut syn);
    f.poll(&mut syn);
    shot(&f, "film", "rested on the old holiday film: its first picture, its length, what removing it frees", &mut text);
    rest_on(&mut f, "/home/una/Media/song.mp3", &mut t);
    f.poll(&mut syn);
    f.poll(&mut syn);
    shot(&f, "sound", "rested on a song: its length", &mut text);
    // A text: its first lines.
    let mut f = face_in(&["/home", "/home/una", "/home/una/Documents"]);
    rest_on(&mut f, "/home/una/Documents/notes.txt", &mut t);
    f.poll(&mut syn);
    f.poll(&mut syn);
    shot(&f, "text", "rested on a text file with kept versions: its first lines", &mut text);
    // A folder, and a row of the list.
    let mut f = face_in(&["/home", "/home/una"]);
    rest_on(&mut f, "/home/una/Documents", &mut t);
    shot(&f, "folder", "rested on a folder: how many things, the largest, when it changed", &mut text);
    let pr = f.pane_rect();
    let i = f.rows().iter().position(|r| r.label == "Films").unwrap();
    f.input(Input::Move { x: pr.x + 40, y: pr.y + i as i32 * 18 + 9 });
    t += 1_000;
    f.input(Input::Tick { ms: t });
    shot(&f, "list-row", "rested on a row of the list: the same card, opening over the map", &mut text);
    // The kept versions, as their own cell.
    let mut fs = volume();
    let mut f = Face::new(usage_of(&mut fs), W, H);
    f.input(Input::Key(Key::Char('h'), NONE));
    let (x, y) = f.cells().iter().find(|c| c.item.label == "Kept versions").unwrap().cell.rect.centre();
    f.input(Input::Move { x, y });
    t += 1_000;
    f.input(Input::Tick { ms: t });
    shot(&f, "kept-versions", "rested on the kept versions: what they are, and how to get the room back", &mut text);
    // At each edge of the view.
    let mut f = face_in(&["/home", "/home/una"]);
    for (name, x, y) in [("edge-top-left", 8, 30), ("edge-top-right", 620, 30), ("edge-bottom-left", 8, 570), ("edge-bottom-right", 620, 570)] {
        f.input(Input::Move { x: 1, y: 5 });
        f.input(Input::Move { x, y });
        t += 1_000;
        f.input(Input::Tick { ms: t });
        f.poll(&mut syn);
        f.poll(&mut syn);
        shot(&f, name, "the pointer near this corner: the card opens where it fits, off the thing it describes", &mut text);
    }
    std::fs::write(dir.join("cards-table.md"), lines.join("\n") + "\n").unwrap();
}

/// THUMB-HEIC (LEDGER SR1680): a photo shown by the small picture its camera stored says so in its kind line. The line that
/// takes was reserved: the card's size is the same before the answer, with that one and with the photo's own.
#[test]
fn thumbheic_the_card_says_whose_picture_it_is() {
    struct Said(Vec<(String, i32)>);
    impl Text for Said {
        fn text(&mut self, _: &mut [u8], _: u32, _: u32, s: &str, _: i32, b: i32, _: [u8; 4], _: (i32, i32)) {
            self.0.push((s.to_string(), b));
        }
    }
    let of = |name: &str| card::Content {
        title: name.into(),
        facts: vec![usage_core::words::kind_line(name, usage_core::NodeKind::File), "In Photos".into()],
        kind: card::kind_of(name),
        path: Some(name.into()),
    };
    let still = Still { w: 4, h: 3, rgba: vec![9; 48], of: None };
    let c = of("trip/IMG_1.HEIC");
    let l = card::layout(&c, W);
    let said = |answer: Option<Preview>| {
        let mut t = Said(Vec::new());
        let px = card::paint(&c, &l, answer.as_ref(), &Default::default(), false, Some(&mut t));
        assert_eq!(px.len() as i32, l.w * l.h * 4);
        assert!(t.0.iter().all(|x| x.1 < l.h - card::PAD), "inside the card");
        (t.0.into_iter().map(|x| x.0).collect::<Vec<_>>(), px)
    };
    let (before, _) = said(None);
    assert_eq!(before, ["trip/IMG_1.HEIC", "Picture (HEIC)", "In Photos"]);
    let (own, a) = said(Some(Preview::Still { still: still.clone(), length_ns: None }));
    assert_eq!(own, before);
    let (stored, b) = said(Some(Preview::Stored(still.clone())));
    assert_eq!(stored, ["trip/IMG_1.HEIC", "Picture (HEIC), from the photo\u{2019}s own small", "picture", "In Photos"]);
    assert_eq!(a, b, "the picture itself is drawn alike");
    // CARD-SIZE (SR1785): what it was made from, on the same line; beside whose picture it is, too.
    let sized = Still { of: Some((3024, 4032)), ..still.clone() };
    let (size, b) = said(Some(Preview::Still { still: sized.clone(), length_ns: None }));
    assert_eq!(size, ["trip/IMG_1.HEIC", "Picture (HEIC), 3024 \u{d7} 4032", "In Photos"]);
    assert_eq!(a, b, "the picture itself is drawn alike");
    let (both, _) = said(Some(Preview::Stored(sized.clone())));
    assert_eq!(both, ["trip/IMG_1.HEIC", "Picture (HEIC), 3024 \u{d7} 4032, from the photo\u{2019}s", "own small picture", "In Photos"]);
    // A narrow card has no line to spare for it: the size goes unsaid and no other line is lost.
    let film = of("a.mp4");
    let l = card::layout(&film, 116);
    assert_eq!(l.chars, 14);
    let film_said = |still: &Still| card::facts_with(&film, &l, Some(&Preview::Still { still: still.clone(), length_ns: Some(1) }));
    assert_eq!((film_said(&sized), l.facts.len()), (l.facts.clone(), 2));
    // Only a photo that can carry one has the line kept for it; a stored picture larger than asked is refused as any is.
    assert_eq!((of("a.heif").reserved(), of("a.avif").reserved(), of("a.jpg").reserved()), (1, 1, 0));
    let ask = Ask { path: "a.heic".into(), kind: PreviewKind::Picture, max_w: 3, max_h: 3, max_bytes: 0, max_lines: 0 };
    assert_eq!(card::accept(&ask, Preview::Stored(still)), Preview::None);
}

/// HEAD-LINES (SR1785): what a text's card shows of it, and nothing for what only its name calls a text.
#[test]
fn headlines_only_what_is_text() {
    let lines = |b: &[u8]| match card::head_lines(b, 6) {
        Preview::Lines(l) => Some(l),
        Preview::None => None,
        p => panic!("{p:?}"),
    };
    let some = |l: &[&str]| Some(l.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(lines(b"one\r\n\ttwo\n\nfour"), some(&["one", "    two", "", "four"]));
    assert_eq!(lines(&b"1\n2\n3\n4\n5\n6\n7\n8"[..]), some(&["1", "2", "3", "4", "5", "6"]));
    assert_eq!(lines(b""), some(&[]));
    assert_eq!(lines("\u{feff}caf\u{e9}".as_bytes()), some(&["caf\u{e9}"]), "a byte order mark is not a letter");
    // A letter of two, three or four bytes cut by the end of what was read.
    for (c, n) in [("\u{e9}", 2), ("\u{20ac}", 3), ("\u{1f600}", 4)] {
        for cut in 1..n {
            assert_eq!(lines(&[b"ab ", &c.as_bytes()[..cut]].concat()), some(&["ab "]), "{cut} of {n} bytes");
        }
    }
    // A zero byte; bytes that are no UTF-8, inside or at the very end (0xFF begins no letter); Latin-1; UTF-16 that does not
    // say so.
    for not in [&b"ab\0cd"[..], b"ab\xffcd", b"ab\xff", b"caf\xe9 au lait", b"a\0b\0"] {
        assert_eq!(lines(not), None, "{not:?}");
    }
}

/// HEAD-LINES-UTF16 (LEDGER SR1825): a text in two-byte letters, either way round, by its mark.
#[test]
fn headlines_utf16_by_its_mark() {
    let some = |l: &[&str]| Preview::Lines(l.iter().map(|s| s.to_string()).collect());
    let wide = |s: &str, big: bool| -> Vec<u8> { s.encode_utf16().flat_map(|u| if big { u.to_be_bytes() } else { u.to_le_bytes() }).collect() };
    for big in [false, true] {
        let b = wide("\u{feff}caf\u{e9}\r\n\ttwo\n\n\u{1f600}", big);
        assert_eq!(card::head_lines(&b, 6), some(&["caf\u{e9}", "    two", "", "\u{1f600}"]));
        assert_eq!(card::head_lines(&b, 2), some(&["caf\u{e9}", "    two"]));
        assert_eq!(card::head_lines(&b[..2], 6), some(&[]), "the mark alone");
        // The last letter is two units, four bytes: cut anywhere it is left out.
        for cut in 1..=4 {
            assert_eq!(card::head_lines(&b[..b.len() - cut], 6), some(&["caf\u{e9}", "    two", ""]), "{cut}");
        }
        // A zero; half of a pair alone, first or before another letter.
        let unit = |u: u16| if big { u.to_be_bytes() } else { u.to_le_bytes() };
        for not in [[0x61, 0], [0xDE00, 0x61], [0xD83D, 0x61]] {
            let b = [&wide("\u{feff}", big)[..], &unit(not[0]), &unit(not[1])].concat();
            assert_eq!(card::head_lines(&b, 6), Preview::None, "{not:x?}");
        }
    }
    // UTF-32 begins as UTF-16 does; its zeros say it is not.
    assert_eq!(card::head_lines(b"\xff\xfe\0\0a\0\0\0", 6), Preview::None);
}
