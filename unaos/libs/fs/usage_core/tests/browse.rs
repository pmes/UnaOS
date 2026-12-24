// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! FINDERTHUMBS (SR1498): the browser's rule (`usage_core::browse`) and the browser row's card. What is asked (only
//! the visible picture and film rows, never a folder, a link or a special file; nearest the viewport's centre first;
//! at most MAX_ASKS), the list and grid geometry, the host-fed settle and dwell, the one glyph table, and the row's
//! card: the usage view's own card for a row the model kept, the same file branch for one it folded away, the words
//! for a link and a special file.

use matrix_core::Kind;
use usage_core::browse::{self, Browse, GLYPHS, Glyph, Mode, Row, Shows, View};
use usage_core::card::{self, PreviewKind};
use usage_core::face::{Item, Target};
use usage_core::held::{Costs, Facts, Held, MemHeld};
use usage_core::model::{Budget, Config, build};
use usage_core::treemap::Rect;

const NOW: u64 = 1_790_000_000;
const DAY: u64 = 86_400;

fn row(i: usize, name: &str, kind: Kind) -> Row {
    Row { path: format!("/Photos/{i:04}-{name}"), name: format!("{i:04}-{name}"), kind, depth: 1 }
}

/// 400 rows cycling through every kind: a folder, a photo, a film, a link named like a photo, a special file named
/// like a photo, a song, a text, an archive, a plain file.
fn mixed() -> Vec<Row> {
    let kinds = [
        ("Trip", Kind::Dir),
        ("beach.jpg", Kind::File),
        ("clip.mp4", Kind::File),
        ("alias.jpg", Kind::Symlink),
        ("fifo.png", Kind::Other),
        ("song.mp3", Kind::File),
        ("notes.txt", Kind::File),
        ("old.tar.gz", Kind::File),
        ("data.bin", Kind::File),
    ];
    (0..400).map(|i| row(i, kinds[i % kinds.len()].0, kinds[i % kinds.len()].1)).collect()
}

#[test]
fn finderthumbs_asks_are_the_visible_pictures_nearest_the_centre() {
    let rows = mixed();
    let view = View { w: 280, h: 30 * browse::ROW_H, scroll: 100 * browse::ROW_H + 9 };
    let vis = browse::visible(Mode::List, view, rows.len());
    assert_eq!(vis, 100..131, "a row any part of which shows");
    let asks = browse::asks(&rows, Mode::List, view);
    let want: Vec<&Row> = vis.clone().map(|i| &rows[i]).filter(|r| r.kind == Kind::File && (r.name.ends_with(".jpg") || r.name.ends_with(".mp4"))).collect();
    let mut got: Vec<&str> = asks.iter().map(|a| a.path.as_str()).collect();
    got.sort();
    let mut w: Vec<&str> = want.iter().map(|r| r.path.as_str()).collect();
    w.sort();
    assert_eq!(got, w, "exactly the visible picture and film rows: never a folder, a link, a special file, never off screen");
    assert!(asks.iter().all(|a| (a.max_w, a.max_h) == (browse::PIC_W as u32, browse::PIC_H as u32)));
    assert!(asks.iter().all(|a| matches!(a.kind, PreviewKind::Picture | PreviewKind::Film)));
    // Nearest the viewport's centre first.
    let centre = view.scroll + view.h / 2;
    let d: Vec<i32> = asks.iter().map(|a| {
        let i = rows.iter().position(|r| r.path == a.path).unwrap();
        (browse::item_rect(Mode::List, view.w, i).centre().1 - centre).abs()
    }).collect();
    assert!(d.windows(2).all(|p| p[0] <= p[1]), "nearest the centre first: {d:?}");
    // A large window asks for everything it shows (SR1608: at a cap of 64 a grid of 153 cells never filled); only a
    // viewport no screen has is capped.
    let all: Vec<Row> = (0..1500).map(|i| row(i, "p.jpg", Kind::File)).collect();
    assert_eq!(browse::asks(&all, Mode::Grid, View { w: 1920, h: 1000, scroll: 0 }).len(), 153);
    assert_eq!(browse::asks(&all, Mode::Grid, View { w: 3840, h: 2160, scroll: 0 }).len(), 680);
    let tall = View { w: 280, h: 1200 * browse::ROW_H, scroll: 0 };
    assert_eq!(browse::asks(&all, Mode::List, tall).len(), browse::MAX_ASKS);
    // The grid asks at its cells' picture size, for its visible cells only.
    let g = View { w: 340, h: 3 * browse::CELL, scroll: 4 * browse::CELL };
    let ga = browse::asks(&all, Mode::Grid, g);
    assert_eq!(ga.len(), 9, "3 columns x 3 rows");
    assert!(ga.iter().all(|a| (a.max_w, a.max_h) == (96, 72)));
    assert!(ga.iter().all(|a| { let i: usize = a.path[8..12].parse().unwrap(); (12..21).contains(&i) }));
}

#[test]
fn finderthumbs_geometry() {
    assert_eq!(browse::list_picture(0), Rect::new(10, 4, 24, 18));
    assert_eq!(browse::list_picture(2), Rect::new(50, 4, 24, 18), "20 px a depth, as the sidebar indents");
    assert_eq!(browse::list_name_x(0), 40);
    assert_eq!(browse::item_rect(Mode::List, 280, 3), Rect::new(0, 81, 280, 27));
    assert_eq!(browse::grid_columns(280), 2);
    assert_eq!(browse::grid_columns(80), 1, "at least one column");
    assert_eq!(browse::item_rect(Mode::Grid, 340, 4), Rect::new(112, 112, 112, 112));
    assert_eq!(browse::grid_picture(), Rect::new(8, 8, 96, 72));
    let n = browse::grid_name();
    assert!(n.y >= 8 + 72 && n.y + n.h <= browse::CELL, "the name under the picture, inside the cell");
    assert_eq!(browse::visible(Mode::Grid, View { w: 340, h: 112, scroll: 56 }, 100), 0..6);
    assert_eq!(browse::visible(Mode::List, View { w: 280, h: 270, scroll: 0 }, 5), 0..5, "never past the end");
}

#[test]
fn finderthumbs_settle_then_ask_and_dwell_then_card() {
    let rows: Vec<Row> = (0..100).map(|i| row(i, "p.jpg", Kind::File)).collect();
    let view = View { w: 280, h: 270, scroll: 0 };
    let mut b = Browse::new();
    assert!(!b.asks(&rows, Mode::List, view).is_empty(), "a viewport that never moved asks");
    // A fling: every frame moves; nothing is asked until it rests SETTLE_MS.
    for t in (1000..1400).step_by(16) {
        b.scrolled(t);
        b.tick(t);
        assert!(b.asks(&rows, Mode::List, view).is_empty(), "no asks while moving ({t})");
    }
    b.tick(1384 + browse::SETTLE_MS - 1);
    assert!(b.asks(&rows, Mode::List, view).is_empty());
    b.tick(1384 + browse::SETTLE_MS);
    assert_eq!(b.asks(&rows, Mode::List, view).len(), 10);
    // The dwell: the card after DWELL_MS on one row; moving to another restarts it.
    b.pointer(Some(3), 2000);
    assert!(!b.tick(2000 + browse::DWELL_MS - 1));
    b.pointer(Some(4), 2400);
    b.tick(2400 + browse::DWELL_MS - 1);
    assert_eq!(b.card(), None);
    assert!(b.tick(2400 + browse::DWELL_MS));
    assert_eq!(b.card(), Some((4, false)));
    // Escape closes it, and it stays closed while the pointer stays.
    b.escape();
    b.tick(5000);
    assert_eq!(b.card(), None);
    // Leaving the row closes; scrolling closes.
    b.pointer(Some(5), 6000);
    b.tick(6600);
    assert_eq!(b.card(), Some((5, false)));
    b.scrolled(6700);
    assert_eq!(b.card(), None);
    // The keyboard's focus: the same dwell, the same card.
    b.focus(Some(7), 7000);
    b.tick(7000 + browse::DWELL_MS);
    assert_eq!(b.card(), Some((7, true)));
    b.pointer(None, 7600);
    assert_eq!(b.card(), None);
}

#[test]
fn finderthumbs_glyph_or_picture_per_kind() {
    assert_eq!(browse::shows("a.jpg", Kind::File), Shows::Picture(PreviewKind::Picture, Glyph::Picture));
    assert_eq!(browse::shows("a.mp4", Kind::File), Shows::Picture(PreviewKind::Film, Glyph::Film));
    assert_eq!(browse::shows("a.jpg", Kind::Symlink), Shows::Glyph(Glyph::Link), "a link is never a picture");
    assert_eq!(browse::shows("a.jpg", Kind::Other), Shows::Glyph(Glyph::Special), "a special file is never a picture");
    assert_eq!(browse::shows("Trip.jpg", Kind::Dir), Shows::Glyph(Glyph::Folder));
    assert_eq!(browse::shows("a.mp3", Kind::File), Shows::Glyph(Glyph::Sound));
    assert_eq!(browse::shows("a.txt", Kind::File), Shows::Glyph(Glyph::Text));
    assert_eq!(browse::shows("a.tar", Kind::File), Shows::Glyph(Glyph::Archive));
    assert_eq!(browse::shows("a.tar.gz", Kind::File), Shows::Glyph(Glyph::Archive), "type_core's one table decides the kind");
    assert_eq!(browse::shows("a.bin", Kind::File), Shows::Glyph(Glyph::File));
    // One table: each glyph once, each mask 16 x 16, each with ink and each different.
    let mut seen: Vec<Glyph> = GLYPHS.iter().map(|e| e.0).collect();
    seen.dedup();
    assert_eq!(seen.len(), GLYPHS.len());
    for (g, m) in GLYPHS.iter() {
        assert!(m.iter().all(|r| r.len() == 16), "{g:?}");
        let px = browse::glyph_rgba(*g, 16, [1, 2, 3, 255]);
        assert!(px.chunks(4).filter(|p| p[3] == 255).count() > 12, "{g:?} has ink");
    }
    let all: Vec<Vec<u8>> = GLYPHS.iter().map(|e| browse::glyph_rgba(e.0, 16, [0, 0, 0, 255])).collect();
    for i in 0..all.len() {
        for j in i + 1..all.len() {
            assert_ne!(all[i], all[j]);
        }
    }
}

// ---- the row's card ----

fn folder() -> MemHeld {
    let mut m = MemHeld::new(Costs { unit: 4096, per_file_blocks: 0, write_margin: 0 });
    let mut at = 0u64;
    for (i, (p, blocks, age)) in [("/Photos/beach.jpg", 900u64, 400u64), ("/Photos/holiday.mp4", 1400, 1100), ("/Photos/city.jpg", 500, 9), ("/Photos/notes.txt", 260, 2)].iter().enumerate() {
        m.file(p, at, *blocks, blocks * 4096, NOW - age * DAY - i as u64);
        at += blocks;
    }
    for i in 0..40 {
        m.file(&format!("/Photos/small{i:02}.jpg"), at, 3, 3 * 4096, NOW - 30 * DAY);
        at += 3;
    }
    m.file("/Photos/shortcut.jpg", at, 1, 30, NOW - 3 * DAY);
    m.facts_mut("/Photos/shortcut.jpg").unwrap().kind = Kind::Symlink;
    m.file("/Photos/printer", at + 1, 1, 0, NOW - 3 * DAY);
    m.facts_mut("/Photos/printer").unwrap().kind = Kind::Other;
    m
}

fn cfg() -> Config {
    Config { now: NOW, old_days: None, old_min_blocks: 0, whole_volume: false }
}

#[test]
fn finderthumbs_row_card_is_the_usage_card() {
    let mut m = folder();
    let u = build(&mut m, "/Photos", &Budget::default(), cfg()).unwrap();
    let total = card::folder_total(&u, "/Photos");
    for p in ["/Photos/beach.jpg", "/Photos/holiday.mp4", "/Photos/notes.txt", "/Photos/small07.jpg"] {
        let i = u.find(p).unwrap_or_else(|| panic!("{p} kept"));
        let n = &u.nodes[i];
        let item = Item { target: Target::Node(i), weight: n.blocks, class: n.class, label: n.name.clone(), mtime: n.mtime };
        let facts = m.facts(p).unwrap();
        assert_eq!(card::content_of_entry(&u, &facts, p), card::content(&u, &item, total), "{p}");
    }
    // The same file in a model that folded it into "Everything else": its own facts, through the same file branch,
    // the same words (its blocks are its lstat's).
    let tight = Budget { top_n: 3, ..Budget::default() };
    let small = build(&mut m, "/Photos", &tight, cfg()).unwrap();
    assert!(small.find("/Photos/small07.jpg").is_none(), "folded away");
    let facts = m.facts("/Photos/small07.jpg").unwrap();
    let folded = card::content_of_entry(&small, &facts, "/Photos/small07.jpg");
    let i = u.find("/Photos/small07.jpg").unwrap();
    let n = &u.nodes[i];
    let kept = card::content(&u, &Item { target: Target::Node(i), weight: n.blocks, class: n.class, label: n.name.clone(), mtime: n.mtime }, total);
    assert_eq!(folded, kept, "the lstat's card is the kept node's card");
    assert_eq!(card::folder_total(&small, "/Photos"), total, "the folder's total is the model's, kept or folded");
    assert_eq!(folded.kind, Some(PreviewKind::Picture));
    assert_eq!(folded.path.as_deref(), Some("/Photos/small07.jpg"));
}

/// The card of a row somewhere in a window.
fn row_card(u: &usage_core::Usage, facts: &Facts, path: &str) -> card::Open<usize> {
    browse::row_card(0, u, facts, path, Rect::new(0, 0, 280, browse::ROW_H), Rect::new(0, 0, 900, 600), false)
}

#[test]
fn finderthumbs_row_card_link_and_special_words() {
    let mut m = folder();
    let tight = Budget { top_n: 3, ..Budget::default() };
    let u = build(&mut m, "/Photos", &tight, cfg()).unwrap();
    for (p, says) in [("/Photos/shortcut.jpg", "A link to another place; it is shown here, never followed."), ("/Photos/printer", "A special file (a device, a pipe or a socket); it is never opened.")] {
        assert!(u.find(p).is_none());
        let c = card::content_of_entry(&u, &m.facts(p).unwrap(), p);
        assert!(c.facts.iter().any(|f| f == says), "{p}: {:?}", c.facts);
        assert_eq!(c.kind, None, "{p}: no preview is ever asked");
        assert_eq!(row_card(&u, &m.facts(p).unwrap(), p).ask(), None);
    }
    // A picture's card asks at the card's box.
    let o = row_card(&u, &m.facts("/Photos/beach.jpg").unwrap(), "/Photos/beach.jpg");
    let (a, c, l) = (o.ask().unwrap(), o.content, o.layout);
    assert_eq!((a.max_w, a.max_h), (card::BOX_W, card::BOX_H));
    // Painted alone, at its layout's size; the same size with and without its answer.
    let pending = card::paint(&c, &l, None, &Default::default(), false, None);
    let none = card::paint(&c, &l, Some(&card::Preview::None), &Default::default(), false, None);
    assert_eq!(pending.len(), (l.w * l.h * 4) as usize);
    assert_eq!(pending.len(), none.len());
    let _: &Facts = &m.facts("/Photos/beach.jpg").unwrap();
}

/// THUMB-PDF (SR1642): a PDF has a picture's place in a row, a cell and the card; until its page comes, a file's glyph.
#[test]
fn thumbpdf_a_document_has_a_pictures_place() {
    use usage_core::browse::{Glyph, Shows, shows};
    use usage_core::card::{PreviewKind, kind_of};
    assert_eq!(kind_of("Report.PDF"), Some(PreviewKind::Page));
    assert!(PreviewKind::Page.pictured() && !PreviewKind::Sound.pictured() && !PreviewKind::Text.pictured());
    assert_eq!(shows("report.pdf", matrix_core::Kind::File), Shows::Picture(PreviewKind::Page, Glyph::File));
    assert_eq!(shows("report.pdf", matrix_core::Kind::Dir), Shows::Glyph(Glyph::Folder));
    assert_eq!(kind_of("report.odt"), None);
}
