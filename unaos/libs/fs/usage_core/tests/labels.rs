// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! AMBERTRUE (SR1381): two places where the view said something not quite true. (1) A share that rounds to nothing
//! but is not nothing reads "under 1%", exactly nothing "0%". (2) A label drawn inside a map cell is never cut at the
//! cell's edge: it is shortened in the middle (the rows' rule, `words::fit_parts`) or not drawn at all.

mod common;
use common::*;

use usage_core::face::{Face, Input, Key, Mods, Text, cell_label, paint};
use usage_core::treemap::Show;
use usage_core::words::share;

#[test]
fn a_share_that_is_not_nothing_never_reads_zero() {
    assert_eq!(share(0, 1_000), "0%");
    assert_eq!(share(4, 1_000), "under 1%");
    assert_eq!(share(1, 2_048), "under 1%");
    assert_eq!(share(5, 1_000), "1%");
    assert_eq!(share(370, 1_000), "37%");
    assert_eq!(share(1_000, 1_000), "100%");
    assert_eq!(share(3, 0), "0%");
}

/// Records every word drawn; measures 7 px a character.
struct Rec(Vec<(String, i32, i32, (i32, i32))>);

impl Text for Rec {
    fn text(&mut self, _p: &mut [u8], _w: u32, _h: u32, s: &str, x: i32, b: i32, _c: [u8; 4], clip: (i32, i32)) {
        self.0.push((s.to_string(), x, b, clip));
    }
    fn width(&mut self, s: &str) -> Option<i32> {
        Some(s.chars().count() as i32 * 7)
    }
}

#[test]
fn a_cell_label_is_shortened_never_cut() {
    let mut fs = volume();
    let mut f = Face::new(usage_of(&mut fs), 480, 320);
    f.input(Input::Key(Key::Char('h'), Mods::default()));
    assert_eq!(f.show, Show::Separate);
    let mut r = Rec(Vec::new());
    paint(&f, Some(&mut r));
    let (mut whole, mut shortened, mut checked) = (0, 0, 0);
    for c in f.cells() {
        let rect = c.cell.rect;
        let clip = (rect.x + 2, rect.x + rect.w - 2);
        for (s, x, _, k) in r.0.iter().filter(|(_, x, b, k)| *x == rect.x + 4 && *b == rect.y + 11 && *k == clip) {
            checked += 1;
            let end = x + s.chars().count() as i32 * 7;
            assert!(end <= k.1, "{s:?} runs to {end}, past {}", k.1);
            if *s == c.item.label {
                whole += 1;
                continue;
            }
            let (head, tail) = s.split_once('\u{2026}').unwrap_or_else(|| panic!("{s:?} is neither {:?} nor shortened", c.item.label));
            assert!(c.item.label.starts_with(head) && c.item.label.ends_with(tail), "{s:?} from {:?}", c.item.label);
            assert!(head.chars().count() + tail.chars().count() >= 3, "{s:?}");
            shortened += 1;
        }
    }
    assert!(checked > 5 && whole > 0, "{checked} {whole}");
    assert!(shortened > 0, "a narrow view must shorten some label: {:?}", r.0.iter().map(|x| &x.0).collect::<Vec<_>>());
    // Too narrow for three of its own characters: no label at all.
    let mut m = |s: &str| s.chars().count() as i32 * 7;
    assert_eq!(cell_label("The file system's own share", 20, &mut m), None);
    assert_eq!(cell_label("Free", 40, &mut m).as_deref(), Some("Free"));
    let mid = cell_label("The file system's own share", 70, &mut m).unwrap();
    assert!(mid.starts_with("The") && mid.ends_with("share") || mid.contains('\u{2026}'), "{mid}");
    assert!(mid.chars().count() as i32 * 7 <= 70);
}
