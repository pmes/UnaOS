// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! BROWSER-FRESH (LEDGER SR1832): what a view does when the volume says something changed. The old picture until the new one; what
//! was selected, where the person was and the card stay with their things, under a new name too; what is selected and gone
//! gives way to its neighbour.

use std::collections::BTreeMap;

use matrix_core::Kind;
use usage_core::browse::{CELL, DWELL_MS, Known, Mode, Pane, ROW_H, Row, View};
use usage_core::card::{Ask, Preview, Previews, Still};
use usage_core::held::{Blocks, Costs, Facts};
use usage_core::model::{Config, Count};
use usage_core::treemap::Rect;

fn row(name: &str) -> Row {
    Row { path: format!("/{name}"), name: name.into(), kind: Kind::File, depth: 0 }
}
fn photos(n: usize) -> Vec<Row> {
    (0..n).map(|i| row(&format!("p{i:03}.jpg"))).collect()
}
const V: View = View { w: 900, h: 578, scroll: 0 };
const ROOM: Rect = Rect { x: 0, y: -22, w: 900, h: 600 };

/// Every file's picture is one colour; `busy`: the file is being made.
#[derive(Default)]
struct Face {
    of: BTreeMap<String, u8>,
    busy: bool,
    asked: Vec<String>,
}
impl Previews for Face {
    fn preview(&mut self, a: &Ask) -> Preview {
        self.asked.push(a.path.clone());
        if self.busy {
            return Preview::Pending;
        }
        let c = self.of.get(&a.path).copied().unwrap_or(1);
        Preview::Still { still: Still { w: 20, h: 10, rgba: vec![c; 800], of: None }, length_ns: None }
    }
}
fn poll(p: &mut Pane, f: &mut Face) -> bool {
    f.asked.clear();
    let c = Count::new(Costs { unit: 512, per_file_blocks: 0, write_margin: 0 }, Config { now: 9, old_days: None, old_min_blocks: 0, whole_volume: false });
    let facts = Facts { id: 1, kind: Kind::File, mtime: 5, size: 9, own: Blocks::Count(1), versions: vec![], trashed_at: None, link_id: None };
    p.poll(Known::SoFar(&c), &mut |_| Some(facts.clone()), f)
}
fn colour(p: &Pane, path: &str) -> Option<u8> {
    p.picture(path).map(|s| s.rgba[0])
}
fn chosen(p: &Pane) -> Option<&str> {
    p.selected().map(|i| p.rows()[i].name.as_str())
}

#[test]
fn fresh_the_old_picture_stays_until_the_new_one_is_in() {
    let mut f = Face::default();
    let mut p = Pane::new(photos(200), Mode::Grid, V, ROOM);
    p.pointer(Some((CELL + 40, 40)), 1_000);
    p.tick(1_000 + DWELL_MS);
    poll(&mut p, &mut f);
    let card = p.card().unwrap().clone();
    assert!(!poll(&mut p, &mut f) && f.asked.is_empty(), "all of it is in");
    f.of.insert("/p001.jpg".into(), 7);
    f.busy = true;
    p.changed(&["/p001.jpg".into(), "/elsewhere.jpg".into()]);
    for _ in 0..3 {
        poll(&mut p, &mut f);
        assert_eq!(f.asked, ["/p001.jpg", "/p001.jpg"], "the card's and the cell's, and no other file's");
        assert_eq!(colour(&p, "/p001.jpg"), Some(1), "the old one until then");
        assert_eq!((p.card().map(|c| (c.item, c.rect, &c.answer))), Some((1, card.rect, &card.answer)));
    }
    f.busy = false;
    assert!(poll(&mut p, &mut f));
    assert_eq!(colour(&p, "/p001.jpg"), Some(7));
    assert!(matches!(&p.card().unwrap().answer, Some(Preview::Still { still, .. }) if still.rgba[0] == 7));
    poll(&mut p, &mut f);
    assert!(f.asked.is_empty(), "asked for no more");
}

#[test]
fn fresh_the_place_the_choice_and_the_card_go_with_their_things() {
    for mode in [Mode::Grid, Mode::List] {
        let line = if mode == Mode::Grid { CELL } else { ROW_H };
        let mut f = Face::default();
        let mut p = Pane::new(photos(400), mode, V, ROOM);
        p.scroll_to(9 * line + 7, 1_000);
        p.tick(2_000);
        let first = p.on_screen().iter().position(|q| p.row_rect(p.rows().iter().position(|r| r.path == **q).unwrap()).y >= 0).map(|k| p.on_screen()[k].to_string()).unwrap();
        let at = |p: &Pane, path: &str| p.rows().iter().position(|r| r.path == path).unwrap();
        let y = p.row_rect(at(&p, &first)).y;
        let chosen_is = at(&p, &first) + 3;
        p.focus(Some(chosen_is), 2_000);
        p.tick(2_000 + DWELL_MS);
        poll(&mut p, &mut f);
        let (card, name) = (p.card().unwrap().clone(), p.rows()[chosen_is].name.clone());
        // Sixteen come before all of it, one goes.
        let mut rows: Vec<Row> = (0..16).map(|i| row(&format!("a{i:02}.jpg"))).chain(photos(400)).collect();
        rows.retain(|r| r.name != "p002.jpg");
        assert!(p.relist(rows.clone(), &[]));
        assert_eq!(chosen(&p), Some(name.as_str()), "{mode:?}");
        // In the grid the things after it may stand a column on: its row keeps the height all the same.
        assert_eq!(p.row_rect(at(&p, &first)).y, y, "{mode:?}");
        poll(&mut p, &mut f);
        let c = p.card().unwrap();
        assert_eq!((c.item, &c.content.title, &c.answer), (at(&p, &format!("/{name}")), &name, &card.answer));
        assert_eq!(c.cell, p.row_rect(c.item));
        assert!(!p.relist(rows.clone(), &[]), "the same again is no news");
        // It has another name now: the same thing, chosen, its card saying the new one, its picture kept.
        let i = at(&p, &format!("/{name}"));
        rows[i] = row("renamed.jpg");
        rows.sort_by(|a, b| a.name.cmp(&b.name));
        p.relist(rows.clone(), &[(format!("/{name}"), "/renamed.jpg".into())]);
        assert_eq!(chosen(&p), Some("renamed.jpg"));
        poll(&mut p, &mut f);
        assert_eq!(p.card().map(|c| c.content.title.as_str()), Some("renamed.jpg"));
    }
}

#[test]
fn fresh_what_is_chosen_and_gone_gives_way_to_its_neighbour() {
    let mut f = Face::default();
    let mut p = Pane::new(photos(20), Mode::List, V, ROOM);
    p.focus(Some(7), 1_000);
    p.tick(1_000 + DWELL_MS);
    poll(&mut p, &mut f);
    assert!(p.card().is_some());
    let without = |v: &[usize]| -> Vec<Row> { photos(20).into_iter().enumerate().filter(|(i, _)| !v.contains(i)).map(|e| e.1).collect() };
    p.relist(without(&[7]), &[]);
    assert_eq!(chosen(&p), Some("p008.jpg"), "the next one, not the first");
    assert!(p.card().is_none(), "the card of what is gone goes with it");
    // The last ones: the one before.
    p.focus(Some(18), 2_000);
    p.relist(without(&[7, 18, 19]), &[]);
    assert_eq!(chosen(&p), Some("p017.jpg"));
    // All gone; and back.
    p.relist(vec![], &[]);
    assert_eq!((chosen(&p), p.view().scroll), (None, 0));
    poll(&mut p, &mut f);
    p.relist(photos(3), &[]);
    assert_eq!(p.rows().len(), 3);
    // A pointer over what is gone rests on nothing.
    p.pointer(Some((40, ROW_H + 5)), 9_000);
    p.relist(vec![row("p000.jpg"), row("p002.jpg")], &[]);
    p.tick(9_000 + 2 * DWELL_MS);
    poll(&mut p, &mut f);
    assert!(p.card().is_none());
    // At the top of the folder the view stays at the top: what comes first is seen.
    let mut p = Pane::new(photos(200), Mode::Grid, V, ROOM);
    p.relist([row("a.jpg")].into_iter().chain(photos(200)).collect(), &[]);
    assert_eq!(p.view().scroll, 0);
}
