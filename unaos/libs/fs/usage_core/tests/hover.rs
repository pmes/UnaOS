// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! USAGE-HOVER (LEDGER SR1594; Peter, R144: "everything hovered over could have something pop up to give user
//! context", R140: "it should integrate with the file browser"): what the card gained. Its kind line, from type_core's
//! one table (an unknown kind says so); the item's exact share of its own folder, absent when that folder is the level
//! shown; `r` reveals the item whose card shows; the keyboard reaches every row's card the pointer does, and an open
//! card follows it; the browser's reveal rule; a view the disk has overtaken says so.

mod common;
use common::*;

use usage_core::browse::{self, Browse, Mode as BMode, Row, View};
use usage_core::card;
use usage_core::face::{Effect, Face, Input, Key, Level, Mods, Target};
use usage_core::model::NodeKind;
use usage_core::treemap::Show;
use usage_core::words;

const NONE: Mods = Mods { shift: false, cmd: false };

fn face() -> Face {
    let mut fs = volume();
    Face::new(usage_of(&mut fs), 960, 600)
}

fn press(f: &mut Face, k: Key) -> Vec<Effect> {
    f.input(Input::Key(k, NONE))
}

fn go_into(f: &mut Face, path: &str) {
    let i = f.usage.find(path).unwrap_or_else(|| panic!("{path}"));
    f.stack.push(Level::Node(i));
    f.relayout();
}

/// Rest the pointer where `target`'s own cell is uncovered.
fn rest_on(f: &mut Face, path: &str, t: &mut u64) {
    f.input(Input::Move { x: 1, y: 5 });
    let r = f.cells().iter().filter(|c| matches!(c.item.target, Target::Node(_)) && f.path_of(c.item.target) == Some(path)).max_by_key(|c| c.cell.depth).unwrap_or_else(|| panic!("no cell {path}")).cell.rect;
    let i = f.usage.find(path).unwrap();
    let (x, y) = if f.usage.nodes[i].kind == NodeKind::Dir { (r.x + 8, r.y + 6) } else { r.centre() };
    f.input(Input::Move { x, y });
    *t += 1_000;
    f.input(Input::Tick { ms: *t });
    assert_eq!(f.card.as_ref().and_then(|c| f.path_of(c.item.target)), Some(path));
}

#[test]
fn usagehover_the_kind_line_is_type_cores_table() {
    for (name, says) in [
        ("photo.JPG", "Picture (JPG)"),
        ("shot.arw", "Picture (ARW)"),
        ("trip.mov", "Film (MOV)"),
        ("song.flac", "Sound (FLAC)"),
        ("notes.md", "Text (MD)"),
        ("report.pdf", "File (PDF)"),
        ("old.tar.gz", "File (GZ)"),
        ("draft.odt", "A kind of file UnaOS does not know (ODT)"),
        ("README", "A file whose name does not say its kind"),
        (".profile", "A file whose name does not say its kind"),
    ] {
        assert_eq!(words::kind_line(name, NodeKind::File), says, "{name}");
    }
    // Every row of the one table has a line, and none of them claims not to know it.
    for (e, _) in type_core::EXT_TABLE {
        let l = words::kind_line(&format!("x.{e}"), NodeKind::File);
        assert!(l.ends_with(&format!("({})", e.to_uppercase())) && !l.contains("not know"), "{l}");
    }
    // What a thing is comes before what it is called.
    assert_eq!(words::kind_line("photo.jpg", NodeKind::Dir), "Folder");
    assert_eq!(words::kind_line("photo.jpg", NodeKind::Link), "Link");
    assert_eq!(words::kind_line("photo.jpg", NodeKind::Other), "Special file");
}

#[test]
fn usagehover_the_share_of_its_own_folder_is_exact_and_absent_at_its_own_level() {
    let mut t = 0;
    // From /home/una, a file drawn inside Media: its share of Media beside its share of the view.
    let mut f = face();
    for p in ["/home", "/home/una"] {
        go_into(&mut f, p);
    }
    let film = "/home/una/Media/holiday-2019.mp4";
    rest_on(&mut f, film, &mut t);
    let (n, m) = (f.usage.find(film).unwrap(), f.usage.find("/home/una/Media").unwrap());
    let of_folder = words::share(f.usage.nodes[n].blocks, f.usage.nodes[m].blocks);
    // The folder's blocks are the exact sum of what is in it and its own record.
    let kids: u64 = f.usage.nodes[m].children.iter().map(|&c| f.usage.nodes[c].blocks).sum();
    assert_eq!(kids + f.usage.nodes[m].own + f.usage.nodes[m].versions.iter().map(|v| v.kept).sum::<u64>(), f.usage.nodes[m].blocks);
    let line = f.card.as_ref().unwrap().content.facts[2].clone();
    assert!(line.contains(&format!(" \u{b7} {of_folder} of Media \u{b7} ")), "{line}");
    assert!(line.contains("of this view"), "{line}");
    // Inside Media the folder IS the view: one share, never a second number and never 100%.
    go_into(&mut f, "/home/una/Media");
    rest_on(&mut f, film, &mut t);
    let line = f.card.as_ref().unwrap().content.facts[2].clone();
    assert!(!line.contains("of Media") && line.contains("of this view"), "{line}");
    // The item in the Trash, seen from outside it, is a share of the Trash.
    let mut f = face();
    for p in ["/home", "/home/una"] {
        go_into(&mut f, p);
    }
    let i = f.usage.find("/home/una/.Trash/old-scan.png").unwrap();
    let item = f.items_of(Level::Node(f.usage.nodes[i].parent.unwrap()), false).into_iter().find(|x| x.target == Target::Node(i)).unwrap();
    let c = card::content_at(&f.usage, &item, 1_000_000, f.usage.find("/home/una"));
    assert!(c.facts[2].contains(" of the Trash \u{b7} "), "{:?}", c.facts);
}

#[test]
fn usagehover_r_reveals_the_item_whose_card_shows() {
    let mut t = 0;
    let mut f = face();
    for p in ["/home", "/home/una", "/home/una/Media"] {
        go_into(&mut f, p);
    }
    // The song is selected; the pointer rests on the film: its card shows, and `r` opens the film.
    let (song, film) = ("/home/una/Media/song.mp3", "/home/una/Media/holiday-2019.mp4");
    f.selected.insert(song.into());
    rest_on(&mut f, film, &mut t);
    assert_eq!(press(&mut f, Key::Char('r')), vec![Effect::Reveal(film.into())]);
    assert!(f.card.is_some(), "asking does not close the card");
    // No card: the selection.
    f.input(Input::Move { x: 1, y: 5 });
    assert_eq!(press(&mut f, Key::Char('r')), vec![Effect::Reveal(song.into())]);
    // The card of a part of the disk has nowhere to open; the selection is not opened in its place.
    let mut f = face();
    press(&mut f, Key::Char('h'));
    f.selected.insert("/home".into());
    let (x, y) = f.cells().iter().find(|c| c.item.label == "Free").unwrap().cell.rect.centre();
    f.input(Input::Move { x, y });
    f.input(Input::Tick { ms: 9_000 });
    assert_eq!(f.card.as_ref().unwrap().content.title, "Free");
    assert!(press(&mut f, Key::Char('r')).is_empty());
}

#[test]
fn usagehover_the_keyboard_reaches_every_rows_card_and_an_open_card_follows() {
    // Every row of the disk's level with the hidden parts as rows of their own, and of the kept versions' level: the
    // card the keyboard opens says exactly what the pointer's says.
    let levels: [fn(&mut Face); 3] = [
        |f| assert_eq!(f.show, Show::Inline),
        |f| {
            press(f, Key::Char('h'));
        },
        |f| {
            f.stack.push(Level::Versions);
            f.relayout();
        },
    ];
    let mut parts = 0;
    for set in levels {
        let mut f = face();
        set(&mut f);
        let n = f.rows().len();
        assert!(n > 1);
        let mut t = 0;
        for i in 0..n {
            // By the keyboard: down to the row; the card opened at the first row follows.
            press(&mut f, Key::Down);
            if i == 0 {
                press(&mut f, Key::Char('i'));
            }
            let k = f.card.clone().unwrap_or_else(|| panic!("no card at row {i}"));
            assert_eq!(k.item.target, f.rows()[i].target, "row {i}");
            assert!(k.by_key);
            parts += matches!(k.item.target, Target::Part(_)) as usize;
            // By the pointer, on the same row.
            let mut g = face();
            set(&mut g);
            let pr = g.pane_rect();
            g.input(Input::Move { x: pr.x + 20, y: pr.y + i as i32 * 18 + 9 });
            t += 1_000;
            g.input(Input::Tick { ms: t });
            let p = g.card.clone().unwrap();
            assert_eq!(p.content, k.content, "row {i}: one card, two ways to it");
            // And what `r` opens is the same.
            assert_eq!(press(&mut f, Key::Char('r')), press(&mut g, Key::Char('r')), "row {i}");
        }
        // Back up, still following.
        press(&mut f, Key::Up);
        assert_eq!(f.card.as_ref().unwrap().item.target, f.rows()[n - 2].target);
        // A card the pointer opened closes on a key, as before.
        press(&mut f, Key::Esc);
        assert!(f.card.is_none());
    }
    assert!(parts >= 4, "the hidden parts were among them: {parts}");
    // Enter goes into the kept versions from their row, as a double click does.
    let mut f = face();
    press(&mut f, Key::Char('h'));
    let i = f.rows().iter().position(|r| r.label == "Kept versions").unwrap();
    for _ in 0..=i {
        press(&mut f, Key::Down);
    }
    assert!(f.status().starts_with("Kept versions"), "the status line says the row: {}", f.status());
    press(&mut f, Key::Enter);
    assert_eq!(f.level(), Level::Versions);
}

fn rows(n: usize) -> Vec<Row> {
    (0..n).map(|i| Row { path: format!("Photos/{i:04}.jpg"), name: format!("{i:04}.jpg"), kind: matrix_core::Kind::File, depth: 0 }).collect()
}

#[test]
fn usagehover_reveal_shows_the_row_whole_in_the_list_and_the_grid() {
    let r = rows(5000);
    for (mode, view) in [(BMode::List, View { w: 280, h: 600, scroll: 0 }), (BMode::Grid, View { w: 960, h: 600, scroll: 0 })] {
        let end = browse::content_h(mode, view.w, r.len()) - view.h;
        for i in [0, 1, 21, 22, 40, 2500, 4321, 4998, 4999] {
            let got = browse::reveal(&r, &format!("Photos/{i:04}.jpg"), mode, view).unwrap();
            assert_eq!(got.row, i);
            assert!((0..=end).contains(&got.scroll), "{mode:?} {i}: {got:?}");
            let q = browse::item_rect(mode, view.w, i);
            assert!(q.y >= got.scroll && q.y + q.h <= got.scroll + view.h, "{mode:?} {i}: whole on screen, {got:?}");
        }
        // Already whole on screen: nothing moves.
        let here = View { scroll: 2700, ..view };
        let seen = browse::visible(mode, here, r.len()).nth(9).unwrap();
        assert_eq!(browse::reveal(&r, &r[seen].path, mode, here).unwrap().scroll, 2700);
    }
    // Not there: no row, never a neighbour. A list shorter than its viewport never scrolls.
    let view = View { w: 280, h: 600, scroll: 0 };
    assert_eq!(browse::reveal(&r, "Photos/5000.jpg", BMode::List, view), None);
    assert_eq!(browse::reveal(&r, "Photos/004", BMode::List, view), None);
    assert_eq!(browse::reveal(&r[..3], "Photos/0002.jpg", BMode::List, view), Some(browse::Reveal { row: 2, scroll: 0 }));
    // The row is selected and has the focus: its card opens by the same dwell.
    let mut b = Browse::new();
    b.pointer(Some(7), 100);
    b.reveal(4321, 1_000);
    assert_eq!(b.selected(), Some(4321));
    assert!(!b.settled(), "the pictures wait for the viewport to rest, as after any scroll");
    b.tick(1_000 + browse::DWELL_MS - 1);
    assert_eq!(b.card(), None);
    b.tick(1_000 + browse::DWELL_MS);
    assert_eq!(b.card(), Some((4321, true)));
}

#[test]
fn usagehover_an_overtaken_view_says_so() {
    let mut f = face();
    let before = (f.crumbs(), f.status(), f.rows().to_vec());
    f.mark_stale("/home/una/Media/song.mp3");
    assert_eq!(f.crumbs(), format!("{} \u{b7} out of date; open it again", before.0));
    assert_eq!(f.status(), "\u{201c}song.mp3\u{201d} is no longer there: it was moved or removed after this view was made.");
    assert_eq!(f.rows(), &before.2[..], "it keeps showing what it measured");
    // Pointing at something still says that thing; the top bar keeps saying the view is out of date.
    let (x, y) = f.cells()[0].cell.rect.centre();
    f.input(Input::Move { x, y });
    assert!(!f.status().contains("no longer there"));
    assert!(f.crumbs().ends_with("out of date; open it again"));
}
