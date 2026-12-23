// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! BROWSER-CARD (LEDGER SR1786; Peter, R144: "everything hovered over could have something pop up to give user context"):
//! one folder of the file browser as a face holds it. Its card opens by the same rest, says the same words and asks the
//! same question as the usage view's; what closes it closes it at once; a link and a special file ask for nothing.

use std::collections::VecDeque;

use matrix_core::Kind;
use usage_core::browse::{DWELL_MS, Known, Mode, Pane, ROW_H, Row, SETTLE_MS, View};
use usage_core::card::{self, Ask, Preview, PreviewKind, Previews, Still};
use usage_core::face::{Face, Input};
use usage_core::held::{Costs, Facts, Held, MemHeld};
use usage_core::model::{Budget, Config, Count, Usage, build};
use usage_core::treemap::Rect;
use usage_core::words;

const NOW: u64 = 1_790_000_000;
const NAMES: [(&str, Kind); 7] = [
    ("Trip", Kind::Dir),
    ("beach.jpg", Kind::File),
    ("data.zzz", Kind::File),
    ("film.mp4", Kind::File),
    ("notes.txt", Kind::File),
    ("printer.png", Kind::Other),
    ("shortcut.jpg", Kind::Symlink),
];
const WINDOW: Rect = Rect { x: 0, y: 0, w: 900, h: 600 };

fn volume() -> MemHeld {
    let mut m = MemHeld::new(Costs { unit: 4096, per_file_blocks: 0, write_margin: 0 });
    m.file("/P/Trip/one.jpg", 0, 300, 1_000_000, NOW - 86_400);
    m.file("/P/Trip/two.jpg", 1_000, 100, 400_000, NOW - 86_400);
    for (i, (n, kind)) in NAMES.iter().enumerate().skip(1) {
        m.file(&format!("/P/{n}"), 10_000 * i as u64, 50 * i as u64, 200_000 * i as u64, NOW - 86_400 * i as u64);
        m.facts_mut(&format!("/P/{n}")).unwrap().kind = *kind;
    }
    m
}
fn rows() -> Vec<Row> {
    NAMES.iter().map(|(n, kind)| Row { path: format!("/P/{n}"), name: n.to_string(), kind: *kind, depth: 0 }).collect()
}
fn model(m: &mut MemHeld) -> Usage {
    build(m, "/P", &Budget::default(), Config { now: NOW, old_days: None, old_min_blocks: 0, whole_volume: false }).unwrap()
}
fn pane() -> Pane {
    Pane::new(rows(), Mode::List, View { w: 280, h: 10 * ROW_H, scroll: 0 }, WINDOW)
}
fn on(i: usize) -> Option<(i32, i32)> {
    Some((40, i as i32 * ROW_H + 9))
}

/// Answers a card's asks from a script and rows' asks with nothing; every ask kept.
#[derive(Default)]
struct Hook {
    cards: Vec<Ask>,
    rows: Vec<Ask>,
    script: VecDeque<Preview>,
    /// The next card answer is a first picture only.
    more: bool,
}
impl Previews for Hook {
    fn preview(&mut self, a: &Ask) -> Preview {
        if a.max_w < card::BOX_W {
            self.rows.push(a.clone());
            return Preview::None;
        }
        self.cards.push(a.clone());
        self.script.pop_front().unwrap_or(Preview::None)
    }
    fn more(&self, _: &Ask) -> bool {
        self.more
    }
}
fn still(v: u8) -> Preview {
    Preview::Still { still: Still { w: 8, h: 6, rgba: [v, v, v, 255].repeat(48), of: Some((800, 600)) }, length_ns: None }
}

/// Rest on row `i` until its card shows.
fn rest(p: &mut Pane, i: usize, u: &Usage, m: &mut MemHeld, h: &mut Hook, t: &mut u64) {
    p.pointer(on(i), *t);
    *t += DWELL_MS;
    p.tick(*t);
    p.poll(Known::Whole(u), &mut |x| m.facts(x), h);
    assert_eq!(p.card().map(|c| c.item), Some(i));
}

#[test]
fn browsercard_is_the_usage_views_card() {
    let (mut m, mut h) = (volume(), Hook::default());
    let u = model(&mut m);
    let mut f = Face::new(u.clone(), 900, 600);
    let mut p = pane();
    let (mut t, mut kinds) = (1_000, Vec::new());
    for (i, r) in rows().iter().enumerate() {
        h.cards.clear();
        rest(&mut p, i, &u, &mut m, &mut h, &mut t);
        let mine = p.card().unwrap().clone();
        assert_eq!(h.cards, mine.ask().into_iter().collect::<Vec<_>>(), "asked once, for the card alone");
        // The same entry in the usage view, by the pointer on its list row.
        let k = f.rows().iter().position(|x| x.label == r.name).unwrap();
        let pr = f.pane_rect();
        f.input(Input::Move { x: 1, y: 5 });
        f.input(Input::Move { x: pr.x + 40, y: pr.y + k as i32 * 18 + 9 });
        t += 1_000;
        f.input(Input::Tick { ms: t });
        f.poll(&mut h); // (the map's pictured cells ask beside it)
        let theirs = f.card.as_ref().unwrap();
        assert_eq!((&mine.content, &mine.layout, &mine.answer), (&theirs.content, &theirs.layout, &theirs.answer), "{}", r.name);
        assert_eq!(mine.ask(), theirs.ask(), "{}: the same question", r.name);
        assert_eq!(mine.paint(false, None), theirs.paint(false, None));
        // Beside its row, whole in the window.
        let (c, q) = (mine.rect, p.row_rect(i));
        assert!(!c.intersects(&q) && c.x >= 0 && c.y >= 0 && c.x + c.w <= WINDOW.w && c.y + c.h <= WINDOW.h, "{c:?} {q:?}");
        kinds.push(mine.ask().map(|a| a.kind));
    }
    // A folder, a kind nobody knows, a special file and a link ask for nothing.
    assert_eq!(kinds, [None, Some(PreviewKind::Picture), None, Some(PreviewKind::Film), Some(PreviewKind::Text), None, None]);
}

#[test]
fn browsercard_opens_after_the_rest_and_closes_at_once() {
    let (mut m, mut h) = (volume(), Hook::default());
    let u = model(&mut m);
    let mut p = pane();
    assert!(!p.resting());
    p.pointer(on(1), 1_000);
    assert!(p.resting());
    p.tick(1_000 + DWELL_MS - 1);
    p.poll(Known::Whole(&u), &mut |x| m.facts(x), &mut h);
    assert!(p.card().is_none(), "not before the rest");
    p.tick(1_000 + DWELL_MS);
    // Before the folder's sizes are in it opens all the same, with what is known (BROWSER-CARD-BIG SR1828), and is filled where it is.
    let count = Count::new(m.costs, u.config);
    let mut looks = 0;
    assert!(p.poll(Known::SoFar(&count), &mut |x| { looks += 1; m.facts(x) }, &mut h));
    let early = p.card().unwrap().clone();
    assert_eq!((early.item, early.content.facts[2].as_str(), early.content.facts.last().unwrap().as_str()), (1, "205 KB", words::COUNTING_AROUND));
    assert!(!p.poll(Known::SoFar(&count), &mut |_| panic!("looked at once a card"), &mut h));
    assert!(p.poll(Known::Whole(&u), &mut |_| panic!("looked at once a card"), &mut h));
    let full = p.card().unwrap().clone();
    assert_eq!((full.item, full.rect, looks), (1, early.rect, 1), "it does not move");
    assert_eq!(full.content, card::content_of_entry(&u, &m.facts("/P/beach.jpg").unwrap(), "/P/beach.jpg"));
    // Moving along the same row keeps it, card and answer.
    let was = p.card().unwrap().clone();
    p.pointer(Some((200, ROW_H + 2)), 2_000);
    assert_eq!(p.card(), Some(&was));
    // Another row, off the list, a scroll, Escape, another size: gone at once, before any frame.
    let ways: [fn(&mut Pane); 5] =
        [|p| p.pointer(on(3), 9_000), |p| p.pointer(None, 9_000), |p| p.scroll_to(5, 9_000), |p| p.escape(), |p| p.resize(View { w: 300, h: 200, scroll: 0 }, WINDOW)];
    for way in ways {
        let (mut p, mut t) = (pane(), 1_000);
        rest(&mut p, 1, &u, &mut m, &mut h, &mut t);
        way(&mut p);
        assert!(p.card().is_none());
    }
    // It was deleted since the folder was listed: no card, and it is not looked for again on every frame.
    let mut looks = 0;
    p.pointer(on(4), 20_000);
    p.tick(21_000);
    for _ in 0..3 {
        p.poll(Known::Whole(&u), &mut |_| { looks += 1; None }, &mut h);
    }
    assert_eq!((p.card(), looks), (None, 1));
    // The keyboard's row opens it as the pointer's does; a row that is not there is no row.
    p.focus(Some(2), 30_000);
    p.tick(30_000 + DWELL_MS);
    p.poll(Known::Whole(&u), &mut |x| m.facts(x), &mut h);
    assert_eq!((p.card().map(|c| (c.item, c.by_key)), p.selected()), (Some((2, true)), Some(2)));
    p.focus(Some(70), 40_000);
    assert_eq!((p.card(), p.selected()), (None, None));
}

#[test]
fn browsercard_keeps_a_first_picture_until_the_real_one() {
    let mut m = volume();
    let u = model(&mut m);
    let mut h = Hook { script: [Preview::Pending, still(9), Preview::Pending, still(200)].into(), more: true, ..Default::default() };
    let (mut p, mut t) = (pane(), 1_000);
    rest(&mut p, 1, &u, &mut m, &mut h, &mut t);
    let rect = p.card().unwrap().rect;
    let mut seen = vec![p.card().unwrap().answer.clone()];
    for _ in 0..3 {
        p.poll(Known::Whole(&u), &mut |x| m.facts(x), &mut h);
        seen.push(p.card().unwrap().answer.clone());
    }
    assert_eq!(seen, [Some(Preview::Pending), Some(still(9)), Some(still(9)), Some(still(200))]);
    h.more = false;
    for _ in 0..5 {
        assert!(!p.poll(Known::Whole(&u), &mut |x| m.facts(x), &mut h));
    }
    assert_eq!(h.cards.len(), 4, "the last one is never asked for again");
    assert_eq!(p.card().unwrap().rect, rect);
    let c = p.card().unwrap();
    assert_eq!(card::facts_with(&c.content, &c.layout, c.answer.as_ref())[0], "Picture (JPG), 800 \u{d7} 600");
}

#[test]
fn browsercard_rows_ask_once_the_list_rests_and_keep_what_is_on_screen() {
    let mut m = volume();
    let u = model(&mut m);
    struct All(usize);
    impl Previews for All {
        fn preview(&mut self, _: &Ask) -> Preview {
            self.0 += 1;
            Preview::Still { still: Still { w: 2, h: 2, rgba: vec![7; 16], of: None }, length_ns: None }
        }
    }
    let mut all = All(0);
    let mut p = Pane::new(rows(), Mode::List, View { w: 280, h: 2 * ROW_H, scroll: 0 }, WINDOW);
    p.scroll_to(0, 1_000);
    let mut none = |_: &str| -> Option<Facts> { None };
    p.tick(1_000 + SETTLE_MS - 1);
    assert!(!p.poll(Known::Whole(&u), &mut none, &mut all) && all.0 == 0, "nothing while it moves");
    p.tick(1_000 + SETTLE_MS);
    assert!(p.poll(Known::Whole(&u), &mut none, &mut all));
    assert!(!p.poll(Known::Whole(&u), &mut none, &mut all));
    assert_eq!((all.0, p.picture("/P/beach.jpg").is_some(), p.picture("/P/Trip")), (1, true, None));
    p.scroll_to(3 * ROW_H, 5_000);
    p.tick(6_000);
    p.poll(Known::Whole(&u), &mut none, &mut all);
    assert!(p.picture("/P/beach.jpg").is_none() && p.picture("/P/film.mp4").is_some(), "only what is on screen is held");
}
