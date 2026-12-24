// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una

//! MATRIX-RENAME (LEDGER SR1917): which part of a name is marked, which names are refused, and the line it is written in. The window over it and a
//! real disk: handlers/matrix/tests/rename.rs.

use usage_core::Rect;
use usage_core::face::{Key, Mods, Text};
use usage_core::name::{Holds, Line, nth, refused, stem};

const NO: Mods = Mods { shift: false, cmd: false };
const SHIFT: Mods = Mods { shift: true, cmd: false };

#[test]
fn rename_the_ending_stays_unless_a_person_changes_it() {
    for (name, folder, marked) in [
        ("photo.jpg", false, "photo"),
        ("a.b.c.txt", false, "a.b.c"),
        ("pack.tar.gz", false, "pack"),
        (".tar.gz", false, ".tar"),
        (".bashrc", false, ".bashrc"),
        ("README", false, "README"),
        ("odd.", false, "odd."),
        ("My folder.d", true, "My folder.d"),
        ("Caf\u{e9} \u{1f642}.png", false, "Caf\u{e9} \u{1f642}"),
        ("", false, ""),
    ] {
        assert_eq!(name.chars().take(stem(name, folder)).collect::<String>(), marked, "{name}");
    }
    assert_eq!([nth("a.jpg", false, 1), nth("a.jpg", false, 2), nth("a.tar.gz", false, 3), nth("v1.2", true, 2), nth("\u{e9}.x", false, 9)], ["a.jpg", "a 2.jpg", "a 3.tar.gz", "v1.2 2", "\u{e9} 9.x"]);
}

#[test]
fn rename_what_no_disk_can_hold_is_refused_in_words() {
    for (name, why) in [
        ("", "at least one letter"),
        ("   ", "spaces alone"),
        ("a/b", "slash"),
        ("a\\b", "slash"),
        ("a\tb", "tab"),
        ("a\nb", "line break"),
        (".", "means a folder"),
        ("..", "means a folder"),
        (".Trash", "Trash"),
        (".trash", "Trash"),
        (&"\u{e9}".repeat(128), "too long"),
    ] {
        for on in [Holds::Any, Holds::Windows] {
            // 128 letters are few enough where letters are counted and not bytes.
            if name.chars().count() == 128 && on == Holds::Windows {
                assert_eq!(refused(name, on), None);
                continue;
            }
            assert!(refused(name, on).is_some_and(|w| w.contains(why)), "{name:?}: {:?}", refused(name, on));
        }
    }
    for name in ["a:b", "why?", "a.", "a ", "<x>"] {
        assert_eq!(refused(name, Holds::Any), None);
        assert!(refused(name, Holds::Windows).unwrap().contains("the disk it is on"), "{name}");
    }
    assert!(refused(&"n".repeat(255), Holds::Any).is_none() && refused(&"n".repeat(256), Holds::Windows).is_some());
    assert_eq!((refused(".hidden", Holds::Any), refused("Caf\u{e9}", Holds::Windows)), (None, None));
}

#[test]
fn rename_the_line_a_name_is_written_in() {
    let mut l = Line::new("photo.jpg", 5);
    let mut go = |keys: &[(Key, Mods)]| {
        keys.iter().for_each(|&(k, m)| assert!(l.key(k, m)));
        let m = l.marked();
        format!("{}|{}|{}", l.text(), l.caret(), l.text().chars().skip(m.start).take(m.len()).collect::<String>())
    };
    assert_eq!(go(&[]), "photo.jpg|5|photo");
    assert_eq!(go(&[(Key::Char('h'), NO), (Key::Char('\u{e4}'), NO)]), "h\u{e4}.jpg|2|", "what is marked gives way to the first letter");
    assert_eq!(go(&[(Key::Back, NO), (Key::Home, NO), (Key::Back, NO), (Key::Delete, NO)]), ".jpg|0|");
    assert_eq!(go(&[(Key::End, SHIFT), (Key::Left, SHIFT)]), ".jpg|3|.jp");
    assert_eq!(go(&[(Key::Left, NO)]), ".jpg|0|", "out of what is marked, to its near end");
    assert_eq!(go(&[(Key::Right, SHIFT), (Key::Right, SHIFT), (Key::Right, NO)]), ".jpg|2|");
    assert_eq!(go(&[(Key::All, NO), (Key::Delete, NO), (Key::Delete, NO), (Key::Back, NO), (Key::Right, NO)]), "|0|");
    assert!(!l.key(Key::Enter, NO) && !l.key(Key::Undo, NO));
}

/// The caret is always in the box, however long the name; nothing is painted outside it.
#[test]
fn rename_the_line_is_painted_in_its_box() {
    struct Bars;
    impl Text for Bars {
        fn text(&mut self, px: &mut [u8], w: u32, _: u32, s: &str, x: i32, y: i32, _: [u8; 4], clip: (i32, i32)) {
            for q in x.max(clip.0)..(x + 6 * s.chars().count() as i32).min(clip.1) {
                px[((y * w as i32 + q) * 4) as usize..][..4].copy_from_slice(&[9, 9, 9, 255]);
            }
        }
        fn width(&mut self, s: &str) -> Option<i32> {
            Some(6 * s.chars().count() as i32)
        }
    }
    let r = Rect::new(20, 10, 100, 20);
    for (name, k) in [("short.txt", Key::Home), ("short.txt", Key::End), (&"long ".repeat(40) as &str, Key::Home), (&"long ".repeat(40), Key::End)] {
        let mut l = Line::new(name, stem(name, false));
        l.key(k, SHIFT);
        for t in [None, Some(&mut Bars as &mut dyn Text)] {
            let words = t.is_some();
            let mut px = vec![7u8; 160 * 40 * 4];
            l.paint(&mut px, 160, 40, r, false, t);
            let touched = |x: i32, y: i32| px[((y * 160 + x) * 4) as usize..][..4] != [7; 4];
            assert!((0..40).all(|y| (0..160).all(|x| touched(x, y) == r.contains(x, y))), "{name:.9} {k:?}");
            if words {
                let caret = l.caret() as i32 * 6;
                let x = r.x + 4 + if caret > r.w - 9 { r.w - 9 } else { caret };
                let ink = |x: i32| &px[((14 * 160 + x.min(r.x + r.w - 3)) * 4) as usize..][..4];
                assert_ne!(ink(x), ink(r.x + 1), "{name:.9} {k:?}: the caret at {x}");
            }
        }
    }
}
