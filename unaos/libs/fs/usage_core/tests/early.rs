// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! BROWSER-CARD-BIG (LEDGER SR1828): the browser's card before its folder's sizes are in. It opens with what one look at
//! the entry says, counts up as the walk goes, never down and never past the end, never moves, and ends as the card that
//! was opened with the sizes in hand. The walk is the usage model's own, whatever order the volume lists its folders in.

use matrix_core::{Entry, Kind, Stat, Volume};
use usage_core::browse::{DWELL_MS, Known, Mode, Pane, ROW_H, Row, View};
use usage_core::card::{self, Ask, Open, Preview, Previews};
use usage_core::held::{Blocks, Costs, Facts, Held, MemHeld, Totals};
use usage_core::model::{Budget, Config, Count, Refusal, Tally, Usage, build, build_watched};
use usage_core::treemap::Rect;
use usage_core::words;

const NOW: u64 = 1_790_000_000;
const CFG: Config = Config { now: NOW, old_days: None, old_min_blocks: 0, whole_volume: false };
const WINDOW: Rect = Rect { x: 0, y: 0, w: 900, h: 600 };

struct Nothing;
impl Previews for Nothing {
    fn preview(&mut self, _: &Ask) -> Preview {
        Preview::None
    }
}

/// A volume that lists every folder in an order of its own, and holds one entry nobody can read.
struct Shuffled(MemHeld, u64);
impl Shuffled {
    fn next(&mut self) -> u64 {
        self.1 ^= self.1 << 13;
        self.1 ^= self.1 >> 7;
        self.1 ^= self.1 << 17;
        self.1
    }
}
impl Volume for Shuffled {
    type Error = ();
    fn list(&mut self, d: &str) -> Result<Vec<Entry>, ()> {
        let mut v = self.0.list(d)?;
        for i in (1..v.len()).rev() {
            let j = self.next() as usize % (i + 1);
            v.swap(i, j);
        }
        Ok(v)
    }
    fn stat(&mut self, p: &str) -> Option<Stat> {
        self.0.stat(p)
    }
    fn read(&mut self, p: &str) -> Option<Vec<u8>> {
        self.0.read(p)
    }
}
impl Held for Shuffled {
    fn facts(&mut self, p: &str) -> Option<Facts> {
        if p.ends_with("unreadable") { None } else { self.0.facts(p) }
    }
    fn totals(&mut self) -> Option<Totals> {
        None
    }
    fn costs(&self) -> Costs {
        self.0.costs()
    }
}

/// /P with four folders, one of them 9,000 files deep in three levels, and two files.
fn volume() -> MemHeld {
    let mut m = MemHeld::new(Costs { unit: 512, per_file_blocks: 0, write_margin: 0 });
    for i in 0..9_000u64 {
        let blocks = 1 + (i * 7919) % 5_000;
        m.counted(&format!("/P/big/part{}/deep{}/f{i}.dat", i % 5, i % 3), blocks, blocks * 512, NOW - 86_400 * (i % 900));
    }
    for i in 0..2_500u64 {
        m.counted(&format!("/P/flat/g{i}"), 3 + i % 50, 9_000, NOW - 86_400 * 5);
    }
    m.counted("/P/big/unreadable", 1 << 40, 1, NOW);
    m.counted("/P/few/one.txt", 9, 4_000, NOW - 86_400);
    m.counted("/P/a photo.jpg", 800, 400_000, NOW - 86_400 * 3);
    m.counted("/P/a film.mp4", 90_000, 40_000_000, NOW - 86_400 * 40);
    // Two names of one file: counted where the walk meets it first.
    for p in ["/P/few/twice.bin", "/P/twice.bin"] {
        m.counted(p, 70, 35_000, NOW - 86_400);
        m.facts_mut(p).unwrap().link_id = Some(77);
    }
    m.put("/P/empty", Facts { id: 0, kind: Kind::Dir, mtime: NOW - 86_400 * 9, size: 0, own: Blocks::Count(8), versions: Vec::new(), trashed_at: None, link_id: None });
    m
}

fn pane(rows: &[(&str, Kind)]) -> Pane {
    let rows = rows.iter().map(|(n, kind)| Row { path: format!("/P/{n}"), name: n.to_string(), kind: *kind, depth: 0 }).collect();
    Pane::new(rows, Mode::List, View { w: 280, h: 10 * ROW_H, scroll: 0 }, WINDOW)
}

fn rest(p: &mut Pane, i: usize, t: &mut u64) {
    p.pointer(Some((40, i as i32 * ROW_H + 9)), *t);
    *t += DWELL_MS;
    p.tick(*t);
}

fn full(u: &Usage, m: &mut MemHeld, path: &str, row: Rect) -> Open<usize> {
    usage_core::browse::row_card(0, u, &m.facts(path).unwrap(), path, row, WINDOW, false)
}

const ROWS: [(&str, Kind); 7] =
    [("big", Kind::Dir), ("flat", Kind::Dir), ("few", Kind::Dir), ("empty", Kind::Dir), ("a photo.jpg", Kind::File), ("a film.mp4", Kind::File), ("twice.bin", Kind::File)];

#[test]
fn early_figures_only_grow_to_the_final_ones() {
    let mut m = volume();
    let mut said_most = 0;
    for seed in [1u64, 0x9E37_79B9, 0xDEAD_BEEF, 42] {
        let u = build(&mut Shuffled(volume(), seed), "/P", &Budget::default(), CFG).unwrap();
        // One pane resting on each row, all of them opened before the walk has said a word.
        let mut count = Count::new(m.costs, CFG);
        let mut panes: Vec<(Pane, Open<usize>)> = (0..ROWS.len())
            .map(|i| {
                let (mut p, mut t) = (pane(&ROWS), 1_000);
                rest(&mut p, i, &mut t);
                assert!(p.poll(Known::SoFar(&count), &mut |x| m.facts(x), &mut Nothing));
                let c = p.card().unwrap().clone();
                (p, c)
            })
            .collect();
        let mut was: std::collections::BTreeMap<String, Tally> = Default::default();
        let mut said = 0;
        let watched = build_watched(&mut Shuffled(volume(), seed), "/P", &Budget::default(), CFG, &mut |path, t| {
            said += 1;
            let end = &u.nodes[u.find(path).unwrap()];
            let old = was.insert(path.to_string(), t.clone()).unwrap_or_default();
            assert!(!old.done && old.items <= t.items && old.blocks <= t.blocks, "{path} went down: {old:?} {t:?}");
            assert!(t.items <= end.items && t.blocks <= end.blocks, "{path} went past the end: {t:?}");
            for (k, l) in t.largest.iter().enumerate() {
                assert!(l.blocks <= end.largest[k].blocks && old.largest.get(k).is_none_or(|o| o.blocks <= l.blocks), "{path} {l:?}");
            }
            if t.done {
                assert_eq!((t.items, t.blocks, &t.largest, t.changed), (end.items, end.blocks, &end.largest, (end.oldest, end.newest)), "{path}");
            }
            count.note(path, t);
            for (p, first) in &mut panes {
                p.poll(Known::SoFar(&count), &mut |_| panic!("looked at once"), &mut Nothing);
                let c = p.card().unwrap();
                assert_eq!((c.rect, c.layout.facts.len()), (first.rect, first.layout.facts.len()));
                let on = format!("/P/{}", ROWS[c.item].0);
                assert_eq!(c.content, card::content_so_far(&count, &m.facts(&on).unwrap(), &on), "it says what is counted now");
            }
        })
        .unwrap();
        said_most = said_most.max(said);
        assert_eq!(format!("{:?}", watched.nodes), format!("{:?}", u.nodes), "watched or not, the same model");
        assert!(was.len() == 4 && was.values().all(|t| t.done), "{:?}", was.keys());
        // The end: the words of a card opened with the sizes in hand; the same size as when it opened.
        for (i, (p, first)) in panes.iter_mut().enumerate() {
            let path = format!("/P/{}", ROWS[i].0);
            p.poll(Known::Whole(&u), &mut |_| panic!("looked at once"), &mut Nothing);
            let (c, today) = (p.card().unwrap().clone(), full(&u, &mut m, &path, p.row_rect(i)));
            assert_eq!(c.content, today.content, "{path}");
            assert_eq!((c.rect, c.layout.w), (first.rect, today.layout.w));
            let says = today.layout.facts.len();
            assert_eq!(c.layout.facts[..says], today.layout.facts[..], "{path}");
            assert!(c.layout.facts[says..].iter().all(String::is_empty) && c.layout.facts.len() - says <= 5, "{path}: {:?}", c.layout.facts);
            assert!(!p.poll(Known::Whole(&u), &mut |_| panic!("looked at once"), &mut Nothing), "and then it is still");
            // Opened when its folder was finished and the one around it not: little room is left over, and it ends the same.
            let late = Open::early(0, &count, &m.facts(&path).unwrap(), &path, card::CARD_W + 16, (0, 0), Rect::new(0, 0, 9, 9), WINDOW, false);
            let mut end = late.clone();
            end.fill_whole(&u, &m.facts(&path).unwrap(), &path);
            assert_eq!((end.rect, &end.content), (late.rect, &today.content));
            assert!(end.layout.facts[..says] == today.layout.facts[..] && end.layout.facts.len() - says <= 2, "{path}: {:?}", end.layout.facts);
        }
    }
    assert!(said_most > 10, "it spoke {said_most} times");
}

#[test]
fn early_card_says_what_it_does_not_know_yet() {
    let mut m = volume();
    let facts = m.facts("/P/big").unwrap();
    let facts = Facts { mtime: NOW - 86_400 * 4, ..facts };
    let mut c = Count::new(m.costs, CFG);
    let says = |c: &Count, f: &Facts, p: &str| card::content_so_far(c, f, p).facts;
    assert_eq!(says(&c, &facts, "/P/big"), ["Folder", "In /P", "Changed 4 days ago", words::COUNTING]);
    let large = |n: &str, blocks| usage_core::model::Large { name: n.into(), blocks, is_trash: false };
    let mut t = Tally { items: 1_025, blocks: 4_000, largest: vec![large("a very long name indeed.dat", 2_000), large("b", 1_000)], ..Default::default() };
    c.note("/P/big", &t);
    let so_far = ["Folder", "In /P", "2 MB so far", "1024 items so far", "Largest so far: a very l\u{2026}deed.dat 1 MB, b 512 KB", "Changed 4 days ago", words::COUNTING];
    assert_eq!(says(&c, &facts, "/P/big"), so_far);
    // The walk has left it: its own figures are whole, only the folder around it is still being counted.
    (t.done, t.changed) = (true, (NOW - 86_400 * 30, NOW - 86_400));
    let mut whole = c.clone();
    whole.note("/P/big", &t);
    let done = ["Folder", "In /P", "2 MB", "1024 items", "Largest: a very l\u{2026}deed.dat 1 MB (50%), b 512 KB (25%)", "Changed between 30 days ago and 1 day ago", words::COUNTING_AROUND];
    assert_eq!(says(&whole, &facts, "/P/big"), done);
    // Given up: at least what was counted, and nobody is told it was all looked at.
    c.stopped = true;
    let stopped = ["Folder", "In /P", "At least 2 MB", "More than 1024 items", "Largest of what was counted: a very l\u{2026}deed.dat 1 MB, b 512 KB", "Changed 4 days ago", words::STOPPED];
    assert_eq!(says(&c, &facts, "/P/big"), stopped);
    assert_eq!(says(&c, &m.facts("/P/twice.bin").unwrap(), "/P/twice.bin")[2..], ["At most 36 KB", "Changed 1 day ago", words::STOPPED]);
    // What a face takes over from the walk, whole or in part, is what the walk said.
    let (mut face, mut walk) = (Count::new(m.costs, CFG), Count::new(m.costs, CFG));
    walk.note("/P/big", &Tally { items: 3, ..Default::default() });
    face.take(&mut walk);
    face.take(&mut walk);
    assert_eq!(face.of("/P/big").unwrap().items, 3, "no news is no change");
    walk.note("/P/big", &t);
    walk.note("/P/few", &Tally { items: 1, ..Default::default() });
    face.take(&mut walk);
    assert_eq!((face.of("/P/big"), face.of("/P/few").unwrap().items, walk.of("/P/big")), (Some(&t), 1, None));
    face.most = 1;
    walk.note("/P/few", &t);
    face.take(&mut walk);
    assert_eq!((face.of("/P/few"), face.of("/P/big")), (None, Some(&t)), "only so many are kept");
}

#[test]
fn early_card_keeps_a_figure_it_has_shown() {
    let mut m = volume();
    let (mut p, mut t) = (pane(&ROWS), 1_000);
    rest(&mut p, 0, &mut t);
    let mut c = Count::new(m.costs, CFG);
    c.note("/P/big", &Tally { items: 500, blocks: 900, ..Default::default() });
    p.poll(Known::SoFar(&c), &mut |x| m.facts(x), &mut Nothing);
    let shown = p.card().unwrap().content.clone();
    assert!(shown.facts.contains(&"499 items so far".to_string()));
    // The face keeps only so many finished folders, and this one was past them: what was shown stays.
    c.most = 0;
    c.note("/P/big", &Tally { items: 9_000, done: true, ..Default::default() });
    assert!(c.of("/P/big").is_none() && !p.poll(Known::SoFar(&c), &mut |x| m.facts(x), &mut Nothing));
    assert_eq!(p.card().unwrap().content, shown);
}

#[test]
fn early_card_past_the_limit_keeps_what_was_counted() {
    let mut m = volume();
    let b = Budget { max_entries: 5_000, ..Budget::default() };
    assert!(matches!(build(&mut m, "/P/big", &b, CFG), Err(Refusal::Budget { what: "entries", .. })));
    let mut c = Count::new(m.costs, CFG);
    let r = build_watched(&mut m, "/P", &b, CFG, &mut |p, t| c.note(p, t));
    assert_eq!(r.err(), Some(Refusal::Budget { what: "entries", seen: 5_001, limit: 5_000 }));
    c.stopped = true;
    // The root and the folder itself are two of the 5,000.
    let says = card::content_so_far(&c, &m.facts("/P/big").unwrap(), "/P/big").facts;
    assert!(says.contains(&"More than 4998 items".to_string()) && says.last().unwrap() == words::STOPPED, "{says:?}");
    // A folder of exactly the limit is not past it.
    let n = build(&mut m, "/P/big", &Budget::default(), CFG).unwrap().entries;
    let exact = Budget { max_entries: n, ..Budget::default() };
    assert!(build_watched(&mut m, "/P/big", &exact, CFG, &mut |_, _| ()).is_ok() && build(&mut m, "/P/big", &exact, CFG).is_ok());
}

#[test]
fn early_card_cuts_long_names_only_as_far_as_its_room() {
    let mut m = MemHeld::new(Costs { unit: 512, per_file_blocks: 0, write_margin: 0 });
    for (i, c) in ['a', 'b', 'c'].iter().enumerate() {
        m.counted(&format!("/P/names/{}.dat", c.to_string().repeat(120)), 1000 - i as u64, 9, NOW - 86_400);
    }
    let u = build(&mut m, "/P", &Budget::default(), CFG).unwrap();
    let (mut p, mut t) = (pane(&[("names", Kind::Dir)]), 1_000);
    rest(&mut p, 0, &mut t);
    p.poll(Known::SoFar(&Count::new(m.costs, CFG)), &mut |x| m.facts(x), &mut Nothing);
    let rect = p.card().unwrap().rect;
    p.poll(Known::Whole(&u), &mut |_| None, &mut Nothing);
    let (c, today) = (p.card().unwrap().clone(), full(&u, &mut m, "/P/names", p.row_rect(0)));
    assert_eq!(c.rect, rect);
    let line = |c: &Open<usize>| c.content.facts.iter().find(|f| f.starts_with("Largest: ")).unwrap().clone();
    assert!(line(&today).chars().count() > 360 && line(&c).chars().count() <= 4 * 47 && line(&c).contains("aaaa\u{2026}"), "{}", line(&c));
    let shown = c.layout.facts.iter().rfind(|l| !l.is_empty()).unwrap();
    assert!(shown.ends_with("Trash is emptied."), "{:?}", c.layout.facts);
}
