// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! A SIZE IS NEVER THE PART THAT IS CUT OFF (SR1363; found by the seat on labelled-07-candidates.png, where the
//! outdated-first rows lost "frees 2..." at the pane's edge). On a narrow face with a long name, every row the pane
//! paints and the status line end INSIDE their space and still carry their size; the name gives way, in the
//! middle. Checked with a hook that measures and with one that does not (the character-count rule).

use usage_core::face::{Face, Input, Key, Mods, Text, candidate_parts, paint};
use usage_core::held::{Costs, MemHeld, Totals, Version};
use usage_core::model::{Budget, Config, build};
use usage_core::words::CHAR_PX;

const NOW: u64 = 1_800_000_000;
const DAY: u64 = 86_400;
const LONG: &str = "holiday-in-the-mountains-with-the-whole-family-2019-final-cut-really-final.mp4";

fn usage() -> usage_core::Usage {
    let mut m = MemHeld::new(Costs { unit: 1_000_000, per_file_blocks: 0, write_margin: 0 });
    m.totals = Some(Totals { block_count: 10_000, free: 1_000, reserve: 100 });
    m.home_list = vec!["/home/a".into()];
    m.file(&format!("/home/a/{LONG}"), 0, 2_500, 2_500_000_000, NOW - 3 * 365 * DAY);
    m.file("/home/a/notes-for-the-annual-general-meeting-of-the-society.txt", 3_000, 10, 10_000_000, NOW - DAY);
    m.facts_mut("/home/a/notes-for-the-annual-general-meeting-of-the-society.txt").unwrap().versions =
        vec![Version { seq: 1, mtime: NOW - 400 * DAY, size: 300_000_000, kept: 300, runs: vec![(4_000, 300)] }];
    m.file(&format!("/home/a/.Trash/{LONG}.old-copy-from-the-other-laptop"), 5_000, 900, 900_000_000, NOW - 500 * DAY);
    m.facts_mut(&format!("/home/a/.Trash/{LONG}.old-copy-from-the-other-laptop")).unwrap().trashed_at = Some(NOW - 12 * DAY);
    let cfg = Config { now: NOW, old_days: Some(365), old_min_blocks: 500, whole_volume: true };
    build(&mut m, "/", &Budget::default(), cfg).unwrap()
}

/// Records what is painted. `measures`: whether it answers `width` (else the core fits by character count).
struct Rec {
    measures: bool,
    calls: Vec<(String, i32, (i32, i32))>,
}

impl Text for Rec {
    fn text(&mut self, _px: &mut [u8], _w: u32, _h: u32, s: &str, x: i32, _b: i32, _c: [u8; 4], clip: (i32, i32)) {
        self.calls.push((s.to_string(), x, clip));
    }
    fn width(&mut self, s: &str) -> Option<i32> {
        // A measuring hook whose advance differs from the fallback's, so the two paths are told apart.
        self.measures.then(|| s.chars().count() as i32 * 7)
    }
}

fn adv(r: &Rec, s: &str) -> i32 {
    s.chars().count() as i32 * if r.measures { 7 } else { CHAR_PX }
}

fn check(f: &Face, measures: bool, sizes: &[String]) -> usize {
    let mut r = Rec { measures, calls: Vec::new() };
    paint(f, Some(&mut r));
    let pr = f.pane_rect();
    let mut rows = 0;
    for (s, x, clip) in &r.calls {
        let in_pane = *x >= pr.x;
        let is_status = clip.0 == 0 && *x == 8 && s != &f.crumbs();
        if !(in_pane || is_status) {
            continue;
        }
        let end = x + adv(&r, s);
        assert!(end <= clip.1, "{s:?} ends at {end}, past {}", clip.1);
        if in_pane {
            assert!(sizes.iter().any(|z| s.starts_with(z.as_str())), "{s:?} lost its size (one of {sizes:?})");
            rows += 1;
        }
    }
    rows
}

#[test]
fn no_row_cuts_its_size() {
    let u = usage();
    let cands = usage_core::candidates(&u);
    let mut f = Face::new(u.clone(), 480, 320);
    assert!(f.pane_rect().w < 200, "a narrow pane");
    for measures in [true, false] {
        // The file list.
        let sizes: Vec<String> = f.pane_parts().iter().map(|p| p[0].0.clone()).collect();
        assert!(check(&f, measures, &sizes) >= 2);
        // The outdated-first list: every row leads with what it frees.
        f.input(Input::Key(Key::Char('c'), Mods::default()));
        let sizes: Vec<String> = cands.iter().map(|c| candidate_parts(&u, c)[0].0.clone()).collect();
        assert!(sizes.iter().all(|z| z.ends_with(" MB") || z.ends_with(" GB")), "{sizes:?}");
        assert_eq!(check(&f, measures, &sizes), cands.len());
        f.input(Input::Key(Key::Esc, Mods::default()));
    }
    // The status line pointing at the long film: its size whole, its name shortened in the middle.
    let (x, y) = f.cells().iter().find(|c| c.item.label == LONG).unwrap().cell.rect.centre();
    f.input(Input::Move { x, y });
    let fitted = f.status_fitted(480 - 16, &mut |s: &str| s.chars().count() as i32 * CHAR_PX);
    assert!(fitted.contains(" \u{b7} 2.5 GB \u{b7} "), "{fitted}");
    assert!(fitted.starts_with("holiday") && fitted.contains('\u{2026}'), "{fitted}");
    assert!(fitted.chars().count() as i32 * CHAR_PX <= 480 - 16, "{fitted}");
    let sizes: Vec<String> = f.pane_parts().iter().map(|p| p[0].0.clone()).collect();
    assert!(check(&f, false, &sizes) >= 2, "the pane and the status line, with the pointer on the film");
}

#[test]
fn the_name_gives_way_in_the_middle() {
    let parts = vec![("57 KB".to_string(), true), (format!("\u{201c}{LONG}\u{201d}"), false), ("cannot be undone".to_string(), false)];
    let mut m = |s: &str| s.chars().count() as i32;
    let row = usage_core::words::fit_parts(&parts, " \u{b7} ", 40, &mut m);
    assert!(row.chars().count() <= 40, "{row}");
    assert!(row.starts_with("57 KB \u{b7} \u{201c}holi"), "{row}");
    assert!(row.ends_with("mp4\u{201d} \u{b7} cannot be undone"), "the end stays whole: {row}");
    assert!(row.contains('\u{2026}'));
    // Too narrow for the rest as well: it shortens too, never the size.
    let row = usage_core::words::fit_parts(&parts, " \u{b7} ", 16, &mut m);
    assert!(row.starts_with("57 KB \u{b7} "), "{row}");
}
